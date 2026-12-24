"""Prints what macOS recorded about programs that crashed, newest first."""

import json
import time
from pathlib import Path

folder = Path.home() / "Library/Logs/DiagnosticReports"
# macOS writes a report a few seconds after the crash.
for _ in range(15):
    reports = sorted(folder.glob("*.ips"), key=lambda f: f.stat().st_mtime, reverse=True)
    if reports:
        break
    time.sleep(2)
else:
    print("No crash reports.")
for file in reports[:3]:
    print("==", file.name)
    try:
        r = json.loads(file.read_text().split("\n", 1)[1])
        print(r.get("exception"), r.get("termination"), r.get("asi"))
        names = [i.get("name", "?") for i in r["usedImages"]]
        thread = r["threads"][r.get("faultingThread", 0)]
        print("thread:", thread.get("name"))
        for f in thread["frames"][:40]:
            print(f"  {names[f['imageIndex']]}: {f.get('symbol', hex(f['imageOffset']))} +{f.get('symbolLocation', 0)}")
    except (ValueError, KeyError, IndexError) as e:
        print("Could not read it:", repr(e))
