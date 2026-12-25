"""Shows what macOS recorded about programs that crashed, newest first.

Each report also becomes a note on the run's summary page.
"""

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
    lines = [file.name]
    try:
        r = json.loads(file.read_text().split("\n", 1)[1])
        lines += [str(r.get(k)) for k in ("exception", "termination", "asi")]
        names = [i.get("name", "?") for i in r["usedImages"]]
        thread = r["threads"][r.get("faultingThread", 0)]
        lines.append(f"thread: {thread.get('name')}")
        for f in thread["frames"][:40]:
            lines.append(f"  {names[f['imageIndex']]}: {f.get('symbol', hex(f['imageOffset']))} +{f.get('symbolLocation', 0)}")
    except (ValueError, KeyError, IndexError) as e:
        lines.append(f"Could not read it: {e!r}")
    text = "\n".join(lines)
    print(text)
    print("::error title=Crash::" + text.replace("%", "%25").replace("\n", "%0A"))
