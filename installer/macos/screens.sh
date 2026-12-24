#!/bin/bash
# Takes pictures of the app on made-up files, for checking the interface.
set -euo pipefail
cd "$(dirname "$0")/../.."
out="$PWD/target/screens"
demo="$out/Demo"
rm -rf "$out"
mkdir -p "$demo/Movies" "$demo/Photos/2024" "$demo/Projects/app" "$demo/Music"
make() { head -c "$2" /dev/zero > "$demo/$1"; }
make "Movies/Family trip.mp4" 90000000
make "Movies/Birthday.mov" 45000000
for i in 1 2 3 4 5 6 7 8; do make "Photos/2024/IMG_$i.heic" $((i * 1500000)); done
make "Projects/app/data.sqlite" 22000000
make "Projects/app/main.swift" 40000
make "Projects/Installer.dmg" 30000000
make "Music/Song.m4a" 12000000
cp "$demo/Movies/Birthday.mov" "$demo/Projects/Birthday copy.mov"
touch -t 202401011200 "$demo/Movies/Birthday.mov"
cat > "$out/home.txt" <<END
wait 3
shot 1-home
END
cat > "$out/map.txt" <<END
wait 3
shot 2-map
key ArrowRight
wait 1
shot 3-selected
key Cmd+Backspace
wait 1
shot 4-trash-question
key Escape
wait 1
key Cmd+/
wait 1
shot 5-shortcuts
key Escape
wait 1
click 1108 24
wait 1
shot 6-tools
click 950 62
wait 3
shot 7-duplicates
key Escape
wait 1
click 1108 24
wait 1
click 950 98
wait 2
shot 8-clean-up
END
cargo build --release --locked --features tour --target-dir target/tour
# Preferences go to a folder of their own.
export HOME="$out/profile" TOUR_OUT="$out"
mkdir -p "$HOME"
TOUR="$out/home.txt" target/tour/release/sauravscope
TOUR="$out/map.txt" target/tour/release/sauravscope "$demo"
python3 - "$out" <<'END'
import struct, sys, zlib
from pathlib import Path
for f in Path(sys.argv[1]).glob("*.ppm"):
    _, size, _, px = f.read_bytes().split(b"\n", 3)
    w, h = map(int, size.split())
    rows = b"".join(b"\0" + px[y * w * 3:(y + 1) * w * 3] for y in range(h))
    part = lambda t, d: struct.pack(">L", len(d)) + t + d + struct.pack(">L", zlib.crc32(t + d))
    head = struct.pack(">LLBBBBB", w, h, 8, 2, 0, 0, 0)
    f.with_suffix(".png").write_bytes(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", head) + part(b"IDAT", zlib.compress(rows)) + part(b"IEND", b""))
    f.unlink()
END
rm -rf "$demo" "$HOME"
ls "$out"
