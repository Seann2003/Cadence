"""Package the native lifecycle test with release assets and sample only this run."""
import argparse
import json
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import time

from memory import observe


def run():
    subprocess.run(["npm", "run", "build"], check=True)
    result = subprocess.check_output([
        "cargo", "test", "--manifest-path", "src-tauri/Cargo.toml", "--release",
        "--locked", "--features", "tauri/custom-protocol", "--test", "lifecycle",
        "--no-run", "--message-format=json-render-diagnostics"
    ], text=True)
    binary, = (r["executable"] for r in map(json.loads, result.splitlines())
               if r.get("executable") and r["target"]["name"] == "lifecycle")
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
        root = Path(tmp).resolve()
        app = root / "Cadence.app"
        contents = app / "Contents"
        (contents / "MacOS").mkdir(parents=True)
        shutil.copy(binary, contents / "MacOS" / "cadence")
        (contents / "Info.plist").write_bytes(plistlib.dumps(dict(
            CFBundleExecutable="cadence", CFBundleIdentifier="local.cadence.lifecycle",
            CFBundleName="Cadence QA", CFBundlePackageType="APPL", LSUIElement=True,
            NSHighResolutionCapable=True,
        )))
        subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True)
        output = root / "output"
        errors = root / "errors"
        command = ["open", "-n", "-g", "-W", "--stdout", str(output), "--stderr", str(errors),
                   "--env", f"CADENCE_RESOURCE_QA={root}", str(app)]
        with subprocess.Popen(command) as proc:
            try:
                for phase in ["switch-25", "switch-50", "switch-75", "long",
                              "stop-2", "stop-5", "stop-10", "settled"]:
                    file = root / phase
                    while not file.exists() or not file.stat().st_size:
                        if proc.poll() is not None:
                            raise RuntimeError(f"Exited before {phase}")
                        time.sleep(0.1)
                    scenario = "cycles" if phase.startswith("stop") or phase == "settled" else "long" if phase == "long" else "switch"
                    args = argparse.Namespace(
                        app="cadence", pid=int(file.read_text()), scenario=scenario,
                        samples=3, interval=0.5, tail=3, extra_pid=[])
                    # A short-lived helper can exit during footprint. Discard
                    # incomplete sets and repeat the entire stationary sample.
                    for attempt in range(3):
                        time.sleep(0.8)
                        try:
                            sample = observe(args)
                            break
                        except ValueError as error:
                            if attempt == 2 or "Incomplete footprint" not in str(error):
                                raise
                            print("Discarding incomplete sample", phase, flush=True)
                    print(phase, json.dumps(sample), flush=True)
                    (root / (phase + ".done")).touch()
                if proc.wait(timeout=15) or "PASS: 100 switches" not in output.read_text():
                    raise RuntimeError("Missing exit verification")
            finally:
                for log in [output, errors]:
                    if log.exists():
                        print(log.read_text()[-1500:])


if __name__ == "__main__":
    run()
