"""Usage: python3 make_icon.py couch-hex.ico

Draw the Couch Hex icon (a hexagon split into the six terrain colors) and write a multi-size .ico."""
import math, struct, sys, zlib

COLORS = [(0x2f, 0x7a, 0x3a), (0xc0, 0x62, 0x3a), (0x8c, 0xc6, 0x5a), (0xe3, 0xc0, 0x4a), (0x8b, 0x91, 0x9c), (0xdc, 0xcb, 0x9c)]
EDGE = (0x07, 0x15, 0x23)

def render(n, ss=4):
    """RGBA rows for an n×n icon, supersampled ss×ss per pixel."""
    cx = cy = n / 2
    R = n * 0.49           # outer radius (pointy-top)
    border = max(1.0, n * 0.05)
    gap = max(0.6, n * 0.022)
    rows = []
    for y in range(n):
        row = []
        for x in range(n):
            acc = [0, 0, 0, 0]
            for sy in range(ss):
                for sx in range(ss):
                    px = x + (sx + 0.5) / ss - cx
                    py = y + (sy + 0.5) / ss - cy
                    # distance from the center to a pointy-top hexagon edge
                    hexd = max(abs(px), abs(px) * 0.5 + abs(py) * math.sqrt(3) / 2)
                    apothem = R * math.sqrt(3) / 2
                    if hexd > apothem:
                        continue
                    if hexd > apothem - border:
                        c = EDGE
                    else:
                        ang = (math.atan2(py, px) + math.pi / 2) % (2 * math.pi)
                        k = int(ang / (math.pi / 3)) % 6
                        # thin dark spokes between wedges
                        off = (ang % (math.pi / 3))
                        r = math.hypot(px, py)
                        if min(off, math.pi / 3 - off) * r < gap / 2:
                            c = EDGE
                        else:
                            c = COLORS[k]
                    acc[0] += c[0]; acc[1] += c[1]; acc[2] += c[2]; acc[3] += 255
            cnt = ss * ss
            a = acc[3] // cnt
            if a:
                row.append((acc[0] * 255 // acc[3], acc[1] * 255 // acc[3], acc[2] * 255 // acc[3], a))
            else:
                row.append((0, 0, 0, 0))
        rows.append(row)
    return rows

def png(rows):
    n = len(rows)
    raw = b''.join(b'\0' + bytes(v for p in r for v in p) for r in rows)
    chunk = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', n, n, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')

def dib(rows):
    n = len(rows)
    hdr = struct.pack('<IiiHHIIiiII', 40, n, n * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    px = b''.join(bytes(v for (r, g, b, a) in row for v in (b, g, r, a)) for row in reversed(rows))
    mask = b'\0' * (((n + 31) // 32) * 4 * n)
    return hdr + px + mask

sizes = [16, 20, 24, 32, 40, 48, 64, 256]
imgs = []
for n in sizes:
    rows = render(n, 4 if n <= 64 else 2)
    imgs.append((n, png(rows) if n >= 256 else dib(rows)))
out = struct.pack('<HHH', 0, 1, len(imgs))
offset = 6 + 16 * len(imgs)
for n, data in imgs:
    out += struct.pack('<BBBBHHII', n % 256, n % 256, 0, 0, 1, 32, len(data), offset)
    offset += len(data)
out += b''.join(d for _, d in imgs)
open(sys.argv[1], 'wb').write(out)
