"""Offline macOS provider verification. Only a signed native binary may run."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile

VENDORS = {
    "codex": ("codex", "2DC432GLL2"),
    "claude": ("com.anthropic.claude-code", "Q6L2SF6YDW"),
}


def sandbox(port, home):
    # HOME alone cannot prevent native Keychain calls. Limit writes to the
    # disposable home and network access to this particular loopback sink.
    return ('(version 1)(allow default)(deny network-outbound)'
            f'(allow network-outbound (remote ip "localhost:{port}"))'
            '(deny process-fork)(deny process-exec (literal "/usr/bin/security"))'
            '(deny mach-lookup (global-name "com.apple.securityd")'
            ' (global-name "com.apple.securityd.xpc")'
            ' (global-name "com.apple.secd"))'
            '(deny file-read-data (subpath "/Users"))'
            '(deny file-write*)'
            f'(allow file-write* (subpath {json.dumps(str(home))}) (literal "/dev/null"))')


def stop(proc):
    if proc.poll() is None:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        proc.wait()


def digest(path):
    checksum = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1024 * 1024), b""):
            checksum.update(chunk)
    return checksum.hexdigest()


def verify(provider, path, probe):
    identifier, team = VENDORS[provider]
    requirement = (f'identifier "{identifier}" and anchor apple generic and '
                   'certificate 1[field.1.2.840.113635.100.6.2.6] exists and '
                   'certificate leaf[field.1.2.840.113635.100.6.1.13] exists and '
                   f'certificate leaf[subject.OU] = "{team}"')
    source = Path(path).resolve(strict=True)
    if not source.is_file() or not os.access(source, os.X_OK):
        raise RuntimeError("Missing native executable")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        binary = root / provider
        shutil.copyfile(source, binary)
        binary.chmod(0o500)
        checksum = digest(binary)
        subprocess.run(["/usr/bin/sandbox-exec", "-p",
                        "(version 1)(allow default)(deny network-outbound)",
                        "/usr/bin/codesign", "--verify", "--strict",
                        "-R=" + requirement, str(binary)],
                       cwd=root, env={"HOME": str(root), "PATH": "/usr/bin:/bin"},
                       timeout=15, check=True)
        versions = probe(binary)
        if not versions or len(set(versions)) != 1 or not re.fullmatch(
                r"[0-9]{1,8}\.[0-9]{1,8}\.[0-9]{1,8}", versions[0]):
            raise RuntimeError("Missing, inconsistent or unsupported version")
        if digest(binary) != checksum or digest(source) != checksum:
            raise RuntimeError("Executable changed during verification")
    print(json.dumps(dict(provider=provider, sha256=checksum, version=versions[0],
                          positive=True, private=True, permissions=True)))


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in VENDORS:
        sys.exit("Usage: verify_providers.py codex|claude /path/to/native/executable")
    # In isolated mode Python omits the script directory. Cadence writes these
    # three embedded modules to its own private temporary directory.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    if sys.argv[1] == "codex":
        from privacy import run
    else:
        from claude_privacy import run
    def expired(*_):
        raise TimeoutError("Provider verification timed out")

    signal.signal(signal.SIGALRM, expired)
    signal.alarm(90)
    verify(sys.argv[1], sys.argv[2], run)
