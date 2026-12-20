"""Sample a running Plinth writing session on macOS without accessing its documents."""

import argparse
import csv
from pathlib import Path
import re
import subprocess
import sys
import time


def read(*command):
    return subprocess.check_output(command, text=True).strip()


def sample(pid):
    info = read("ps", "-p", pid, "-o", "lstart=,rss=,comm=").split(maxsplit=6)
    if len(info) != 7 or Path(info[6]).name.lower() != "plinth":
        raise SystemExit("Expected the PID of a running Plinth window.")
    text = read("footprint", "-p", pid)
    match = re.search(r"Footprint:\s*([0-9.]+)\s*(KB|MB|GB)\b", text)
    if not match:
        raise SystemExit("No physical footprint available.")
    footprint = float(match[1]) * {"KB": 1 / 1024, "MB": 1, "GB": 1024}[match[2]]
    return info[:5], footprint, int(info[5]) / 1024


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("--seconds", type=int, default=7200)
    parser.add_argument("--interval", type=int, default=60)
    args = parser.parse_args()
    if min(args.pid, args.seconds, args.interval) < 1:
        parser.error("PID, seconds and interval must be positive")
    writer = csv.writer(sys.stdout)
    writer.writerow(["elapsed_s", "footprint_mb", "rss_mb", "footprint_delta_mb"])
    start = time.monotonic()
    identity = None
    due = 0
    while True:
        time.sleep(max(0, start + due - time.monotonic()))
        current, footprint, rss = sample(str(args.pid))
        if identity is None:
            identity, initial = current, footprint
        if current != identity:
            raise SystemExit("Plinth restarted during the session.")
        elapsed = time.monotonic() - start
        writer.writerow([round(elapsed, 2), footprint, round(rss, 2), footprint - initial])
        sys.stdout.flush()
        if elapsed >= args.seconds:
            break
        due = min(args.seconds, (int(elapsed) // args.interval + 1) * args.interval)


if __name__ == "__main__":
    main()
