"""Draws the interface icons and writes them to icons.ttf.

Windows has an icon font of its own; other systems use this one. The code
points match the ones in src/widgets.rs. Needs only Python.
"""
import math
import struct
from pathlib import Path

UNITS, WIDTH = 2048, 1.7  # font units per em, line width on the 24-unit grid


def arc(cx, cy, r, a, b):
    n = max(6, int(abs(b - a) / 12))
    return [(cx + r * math.cos(math.radians(a + (b - a) * i / n)), cy + r * math.sin(math.radians(a + (b - a) * i / n))) for i in range(n + 1)]


def ring(cx, cy, r):
    return arc(cx, cy, r, 0, 360)


def box(l, t, r, b, c=2):
    p = arc(r - c, t + c, c, -90, 0) + arc(r - c, b - c, c, 0, 90) + arc(l + c, b - c, c, 90, 180) + arc(l + c, t + c, c, 180, 270)
    return p + p[:1]


FOLDER = [(3, 7.5), *arc(5, 7, 2, 180, 270), (9, 5), (11, 7.5), *arc(19, 9.5, 2, -90, 0), *arc(19, 17, 2, 0, 90), *arc(5, 17, 2, 90, 180), (3, 7.5)]
# Lines through points, y down, on a 24 by 24 grid.
ICONS = {
    0xE80F: [[(3.5, 11.5), (12, 4), (20.5, 11.5)], [(6, 9.5), (6, 20), (10, 20), (10, 14.5), (14, 14.5), (14, 20), (18, 20), (18, 9.5)]],
    0xE72B: [[(20, 12), (4, 12)], [(11, 5), (4, 12), (11, 19)]],
    0xE72A: [[(4, 12), (20, 12)], [(13, 5), (20, 12), (13, 19)]],
    0xE74A: [[(12, 20), (12, 4)], [(5, 11), (12, 4), (19, 11)]],
    0xE72C: [arc(12, 12, 8, 0, 315), [(18.2, 2.8), (18.2, 6.9), (14, 6.9)]],
    0xE721: [ring(10.5, 10.5, 6.5), [(15.3, 15.3), (20.5, 20.5)]],
    0xE713: [[(4, 7), (12, 7)], [(18, 7), (20, 7)], ring(15, 7, 2.6), [(4, 17), (6, 17)], [(12, 17), (20, 17)], ring(9, 17, 2.6)],
    0xE8B7: [FOLDER],
    0xE838: [[(4.5, 19), (3, 17), (3, 7), (5, 5), (9, 5), (11, 7.5), (18, 7.5), (19, 9), (19, 11)], [(4.5, 19), (7.5, 11), (22, 11), (18.5, 19), (4.5, 19)]],
    0xE74D: [[(4.5, 7), (19.5, 7)], [(9.5, 7), (9.5, 4), (14.5, 4), (14.5, 7)], [(6.5, 7), (7.5, 20), (16.5, 20), (17.5, 7)], [(10.3, 10.5), (10.3, 16.5)], [(13.7, 10.5), (13.7, 16.5)]],
    0xE8C8: [box(8, 8, 20, 20), [(5, 16), (4, 15), (4, 6), (6, 4), (15, 4), (16, 5)]],
    0xE8A7: [[(19, 13), (19, 18), (17, 20), (6, 20), (4, 18), (4, 7), (6, 5), (11, 5)], [(14, 4), (20, 4), (20, 10)], [(20, 4), (11, 13)]],
    0xE711: [[(6, 6), (18, 18)], [(18, 6), (6, 18)]],
    0xE7BA: [[(12, 4), (21, 20), (3, 20), (12, 4)], [(12, 10), (12, 14.5)], [(12, 17.2), (12, 17.3)]],
    0xEDA2: [box(3, 7, 21, 17), [(7, 12), (7.1, 12)], [(11, 12), (17, 12)]],
    0xE88E: [box(7, 9, 17, 21), [(9, 9), (9, 3), (15, 3), (15, 9)], [(11, 6), (11, 6.1)], [(13, 6), (13, 6.1)]],
    0xE968: [ring(12, 12, 8.5), [(3.5, 12), (20.5, 12)], [(12 + 4 * math.cos(math.radians(a)), 12 + 8.5 * math.sin(math.radians(a))) for a in range(0, 361, 12)]],
    0xE958: [ring(12, 12, 8.5), ring(12, 12, 2.2)],
    0xE71C: [[(4, 6), (20, 6)], [(7, 12), (17, 12)], [(10, 18), (14, 18)]],
    0xE76C: [[(8, 4), (16, 12), (8, 20)]],
    0xE753: [[*arc(7, 14.5, 4, 90, 250), *arc(12, 10.5, 5, 190, 340), *arc(17.5, 14.5, 4, 280, 450), (7, 18.5)]],
    0xE90D: [box(3, 5, 21, 19), [(15, 5), (15, 19)]],
    0xE765: [box(2.5, 6, 21.5, 18), [(8, 14.8), (16, 14.8)], *[[(x, y), (x + 0.1, y)] for x, y in [(6, 9.5), (9, 9.5), (12, 9.5), (15, 9.5), (18, 9.5), (7.5, 12), (10.5, 12), (13.5, 12), (16.5, 12)]]],
    0xE73E: [[(4.5, 12.5), (9.5, 17.5), (19.5, 7)]],
    0xE90F: [[(14, 10), (4.6, 19.4)], arc(17, 7, 4.3, -10, 280)[::-1], [(17.7, 2.8), (15.6, 5.9), (18.1, 8.4), (21.2, 6.3)]],
    0xEA99: [[(19.5, 4.5), (13, 11)], [(9.5, 9), (15, 14.5), (12, 20), (4, 12), (9.5, 9)], [(8, 16), (10, 13.7)]],
    0xE81C: [arc(12.5, 12, 8, -160, 150), [(3.6, 5), (4.6, 9.2), (8.8, 8.3)], [(12.5, 7.5), (12.5, 12), (15.8, 14)]],
    0xE74E: [[(4, 4), (16.5, 4), (20, 7.5), (20, 20), (4, 20), (4, 4)], [(8, 4), (8, 9), (15, 9), (15, 4)], [(7.5, 20), (7.5, 13.5), (16.5, 13.5), (16.5, 20)]],
    0xE948: [[(12, 4.5), (12, 19.5)], [(4.5, 12), (19.5, 12)]],
    0xE949: [[(4.5, 12), (19.5, 12)]],
    0xE756: [box(3, 4.5, 21, 19.5), [(7, 9), (10.5, 12), (7, 15)], [(12.5, 15.5), (17, 15.5)]],
    0xE946: [ring(12, 12, 8.5), [(12, 11), (12, 16.5)], [(12, 7.6), (12, 7.7)]],
    0xE8A5: [[(14, 3.5), (6, 3.5), (6, 20.5), (18.5, 20.5), (18.5, 8), (14, 3.5)], [(14, 3.5), (14, 8), (18.5, 8)]],
    0xE896: [[(12, 3.5), (12, 15.5)], [(6.5, 10), (12, 15.5), (17.5, 10)], [(4.5, 20.5), (19.5, 20.5)]],
    0xE8A3: [ring(10.5, 10.5, 6.5), [(15.3, 15.3), (20.5, 20.5)], [(7.5, 10.5), (13.5, 10.5)], [(10.5, 7.5), (10.5, 13.5)]],
}


def capsule(a, b):
    """Outline of a thick line with round ends, always in the same direction."""
    (x0, y0), (x1, y1), r = a, b, WIDTH / 2
    t = math.degrees(math.atan2(y1 - y0, x1 - x0))
    return arc(x1, y1, r, t - 90, t + 90) + arc(x0, y0, r, t + 90, t + 270)


def glyph(lines):
    k = UNITS / 24
    contours = []
    for line in lines:
        for a, b in zip(line, line[1:]):
            pts = [(round(x * k), round((21 - y) * k)) for x, y in capsule(a, b)]
            contours.append([p for i, p in enumerate(pts) if p != pts[i - 1]])
    flat = [p for c in contours for p in c]
    xs, ys = [p[0] for p in flat], [p[1] for p in flat]
    out = struct.pack(">hhhhh", len(contours), min(xs), min(ys), max(xs), max(ys))
    end = -1
    for c in contours:
        end += len(c)
        out += struct.pack(">H", end)
    out += struct.pack(">H", 0)
    # Bit 0: on the curve. Bit 6: contours overlap.
    out += bytes([0x41] + [0x01] * (len(flat) - 1))
    for axis in (0, 1):
        last = 0
        for p in flat:
            out += struct.pack(">h", p[axis] - last)
            last = p[axis]
    return out + b"\0" * (-len(out) % 4), len(flat), len(contours), min(xs)


codes = sorted(ICONS)
glyf, loca, metrics, most = b"", [0, 0], [(UNITS, 0)], (0, 0)
for c in codes:
    data, points, contours, left = glyph(ICONS[c])
    glyf += data
    loca.append(len(glyf))
    metrics.append((UNITS, left))
    most = (max(most[0], points), max(most[1], contours))
n = len(codes) + 1
up, down = round(UNITS * 21 / 24), -round(UNITS * 3 / 24)

# Character map, format 4, one segment per icon.
seg = [(c, c, (i + 1 - c) & 0xFFFF) for i, c in enumerate(codes)] + [(0xFFFF, 0xFFFF, 1)]
power = 2 ** int(math.log2(len(seg)))
sub = struct.pack(">HHHHHHH", 4, 16 + 8 * len(seg), 0, 2 * len(seg), 2 * power, int(math.log2(power)), 2 * (len(seg) - power))
sub += b"".join(struct.pack(">H", s[1]) for s in seg) + b"\0\0" + b"".join(struct.pack(">H", s[0]) for s in seg)
sub += b"".join(struct.pack(">H", s[2]) for s in seg) + b"\0\0" * len(seg)

names = {1: "SauravScope Icons", 2: "Regular", 3: "SauravScope Icons 1", 4: "SauravScope Icons", 5: "Version 1.0", 6: "SauravScopeIcons-Regular"}
records, strings = b"", b""
for i, s in names.items():
    raw = s.encode("utf-16-be")
    records += struct.pack(">HHHHHH", 3, 1, 0x409, i, len(raw), len(strings))
    strings += raw

tables = {
    b"OS/2": struct.pack(">HhHHH11h10sLLLL4sHHHhhhHHLLhhHHH", 4, UNITS, 400, 5, 0, *([0] * 11), b"\0" * 10, 0, 1 << 28, 0, 0, b"SAUR", 0x40, codes[0], codes[-1], up, down, 0, up, -down, 0, 0, 0, up, 0, 0, 0),
    b"cmap": struct.pack(">HHHHL", 0, 1, 3, 1, 12) + sub,
    b"glyf": glyf,
    b"head": struct.pack(">LLLLHHqqhhhhHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 3, UNITS, 0, 0, 0, down, UNITS, up, 0, 8, 2, 1, 0),
    b"hhea": struct.pack(">LhhhHhhhhhhhhhhhH", 0x10000, up, down, 0, UNITS, 0, 0, UNITS, 1, 0, 0, 0, 0, 0, 0, 0, n),
    b"hmtx": b"".join(struct.pack(">Hh", *m) for m in metrics),
    b"loca": b"".join(struct.pack(">L", o) for o in loca),
    b"maxp": struct.pack(">LHHHHHHHHHHHHHH", 0x10000, n, most[0], most[1], 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0),
    b"name": struct.pack(">HHH", 0, len(names), 6 + len(records)) + records + strings,
    b"post": struct.pack(">LLhhLLLLL", 0x30000, 0, 0, 0, 0, 0, 0, 0, 0),
}


def checksum(b):
    b += b"\0" * (-len(b) % 4)
    return sum(struct.unpack(f">{len(b) // 4}L", b)) & 0xFFFFFFFF


power = 2 ** int(math.log2(len(tables)))
head = struct.pack(">LHHHH", 0x10000, len(tables), 16 * power, int(math.log2(power)), 16 * (len(tables) - power))
at, directory, body = 12 + 16 * len(tables), b"", b""
for tag, data in sorted(tables.items()):
    directory += struct.pack(">4sLLL", tag, checksum(data), at + len(body), len(data))
    body += data + b"\0" * (-len(data) % 4)
font = bytearray(head + directory + body)
where = bytes(font).index(struct.pack(">L", 0x5F0F3CF5)) - 4
font[where:where + 4] = struct.pack(">L", (0xB1B0AFBA - checksum(bytes(font))) & 0xFFFFFFFF)
Path(__file__).with_name("icons.ttf").write_bytes(font)
print(len(codes), "icons,", len(font), "bytes")
