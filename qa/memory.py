#!/usr/bin/env python3
"""Local macOS physical-footprint sampling. See qa/memory.md for the protocol."""
import argparse
from collections import Counter
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import re
from statistics import median
import subprocess
import sys
import time

MIB = 1024**2
BUCKETS = ("app", "helpers", "providers", "tools")
SCENARIOS = ("idle", "solo", "long", "switch", "cycles")


def shell(*args):
    # Neither capture command lines/environment nor retain process names in reports.
    p = subprocess.run(args, capture_output=True, text=True, errors="replace", timeout=15)
    if p.returncode:
        raise ValueError(f"{Path(args[0]).name} failed. Check permissions and target lifetime.")
    return p.stdout


def processes():
    rows = shell("/bin/ps", "-U", str(os.getuid()), "-o", "pid=,ppid=,comm=")
    table = {}
    for row in rows.splitlines():
        fields = row.split(None, 2)
        if len(fields) == 3:
            pid, parent, exe = fields
            table[int(pid)] = (int(parent), exe)
    return table


def roots(app, table, target=None):
    name = r"cadence" if app == "cadence" else r"T3 Code(?: \(Beta\))?"
    pattern = re.compile(rf"/{name}\.app/Contents/MacOS/{name}$", re.I)
    # Electron may run the same executable for both the app and server.
    return [pid for pid, (parent, exe) in table.items()
            if (target is None or pid == target) and pattern.search(exe)
            and table.get(parent, (None, ""))[1] != exe]


def role(exe, app_exe):
    if exe == app_exe:
        return "app"
    name = os.path.basename(exe)
    if name in ("codex", "claude") or "/claude/versions/" in exe:
        return "providers"
    if (exe.startswith("/System/") or " Helper" in name
            or name == "t3-resource-monitor"):
        return "helpers"
    return "tools"


def group(table, responsible, root, extras):
    if root not in table or not set(extras).issubset(table):
        raise ValueError("Target exited. Repeat with a stable workload.")
    if responsible(root) != root:
        raise ValueError("Cannot attribute app helpers. Launch the packaged app from Finder.")
    members = {pid for pid in table if responsible(pid) == root}
    members.update([root, *extras])
    # WebKit XPC services can have launchd as their parent. Follow both links.
    while True:
        added = {pid for pid, (parent, _) in table.items() if parent in members} - members
        if not added:
            break
        members.update(added)
    if os.getpid() in members:
        raise ValueError("Sampler belongs to the measured app. Use a separate Finder-launched terminal.")
    return {pid: role(table[pid][1], table[root][1]) for pid in members}


def parse(report, members):
    rows = re.findall(r"\[(\d+)\]:[^\n]*?Footprint:\s+(\d+) B\b", report)
    sizes = {int(pid): int(size) for pid, size in rows}
    if set(sizes) != set(members):
        raise ValueError("Incomplete footprint. Process may have exited or denied access.")
    # Multi-PID summary de-duplicates shared objects. Never sum individual peaks.
    total = re.search(r"Summary Footprint:\s+(\d+) B\b", report)
    if len(sizes) > 1 and not total:
        raise ValueError("Missing de-duplicated footprint summary.")
    combined = int(total[1]) if total else next(iter(sizes.values()))
    counts = Counter(members.values())
    summary = {key: sum(sizes[pid] for pid in members if members[pid] == key)
               for key in BUCKETS}
    return {"counts": counts, "bytes": {**summary, "combined": combined}}


def observe(args):
    if sys.platform != "darwin":
        raise ValueError("This collector requires macOS.")
    lib = ctypes.CDLL("/usr/lib/libSystem.B.dylib")
    responsible = getattr(lib, "responsibility_get_pid_responsible_for_pid", None)
    if not responsible:
        raise ValueError("No macOS responsible PID lookup. WebKit attribution is inconclusive.")
    responsible.argtypes = [ctypes.c_int]
    responsible.restype = ctypes.c_int
    table = processes()
    choices = roots(args.app, table, args.pid)
    if len(choices) != 1:
        raise ValueError(f"Expected one packaged {args.app} app. Found {len(choices)}.")
    root = choices[0]
    launch = shell("/bin/ps", "-p", str(root), "-o", "lstart=")
    run = hashlib.sha256(f"{root} {launch}".encode()).hexdigest()[:16]
    records = []
    start = time.monotonic()
    for i in range(args.samples):
        time.sleep(max(0, start + i * args.interval - time.monotonic()))
        members = group(processes(), responsible, root, args.extra_pid)
        report = shell("/usr/bin/footprint", "--noCategories", "-f", "bytes", *map(str, members))
        record = parse(report, members)
        record["seconds"] = round(time.monotonic() - start, 3)
        records.append(record)
    if launch != shell("/bin/ps", "-p", str(root), "-o", "lstart="):
        raise ValueError("App restarted during measurement.")
    settled = records[-args.tail:]
    notes = []
    if any(not row["counts"]["helpers"] for row in records):
        notes.append("Missing app helpers")
    if args.scenario in ("idle", "cycles") and any(
            row["counts"]["providers"] or row["counts"]["tools"] for row in settled):
        notes.append("Provider or tool processes remain during settled samples")
    if args.scenario == "solo" and any(
            row["counts"]["providers"] != 1 for row in records):
        notes.append("Did not observe exactly one provider in each sample")
    return {
        "app": args.app, "launch": run, "scenario": args.scenario,
        "system": [platform.mac_ver()[0], platform.machine()],
        "interval": args.interval, "tail": args.tail, "notes": notes,
        "settled_mib": {key: round(median(r["bytes"][key] for r in settled) / MIB, 3)
                        for key in (*BUCKETS, "combined")},
        "sampled_peak_mib": round(max(r["bytes"]["combined"] for r in records) / MIB, 3),
        "samples": records,
    }


def compare(files):
    runs = [json.loads(Path(file).read_text()) for file in files]
    if len(runs) != 6 or len({r["launch"] for r in runs}) != 6:
        raise ValueError("Use three distinct launches of each app.")
    if len({(r["scenario"], *r["system"], r["interval"], r["tail"], len(r["samples"]))
            for r in runs}) != 1:
        raise ValueError("Scenario, system or sampling settings differ.")
    output = {"scenario": runs[0]["scenario"], "notes": [n for r in runs for n in r["notes"]]}
    for app in ("cadence", "t3"):
        selected = [r for r in runs if r["app"] == app]
        if len(selected) != 3:
            raise ValueError("Use three runs per app.")
        combined = [r["settled_mib"]["combined"] for r in selected]
        output[app] = {
            "median_settled_mib": {k: median(r["settled_mib"][k] for r in selected)
                                   for k in (*BUCKETS, "combined")},
            "settled_range_mib": [min(combined), max(combined)],
            "sampled_peaks_mib": [r["sampled_peak_mib"] for r in selected],
        }
    if output["cadence"]["settled_range_mib"][1] >= output["t3"]["settled_range_mib"][0]:
        output["notes"].append("Cadence is not lower across all runs or ranges overlap")
    output["assessment"] = ("inconclusive" if output["notes"]
                            else "lower observed range; verify matching and attribution manually")
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", choices=("cadence", "t3", "compare"))
    parser.add_argument("reports", nargs="*")
    parser.add_argument("--scenario", choices=SCENARIOS, default="idle")
    parser.add_argument("--samples", type=int, default=15)
    parser.add_argument("--tail", type=int, default=5)
    parser.add_argument("--interval", type=float, default=1)
    parser.add_argument("--pid", type=int, help="Select a specific packaged app root when testing a separate profile.")
    parser.add_argument("--extra-pid", type=int, action="append", default=[])
    args = parser.parse_args()
    if not 1 <= args.tail <= args.samples or not 0.25 <= args.interval <= 60:
        parser.error("Require 1 <= tail <= samples and interval from 0.25 to 60 seconds.")
    if args.app != "compare" and args.reports:
        parser.error("Report filenames only apply to compare.")
    try:
        result = compare(args.reports) if args.app == "compare" else observe(args)
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        parser.error(str(exc))
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
