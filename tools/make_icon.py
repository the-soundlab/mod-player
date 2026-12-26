"""Erzeugt assets/icon.ico und assets/icon_128.rgba ohne externe Bibliotheken."""
import struct, zlib, sys, os

N = 512  # Arbeitsauflösung (wird heruntergerechnet)
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets")


def lerp(a, b, t):
    return a + (b - a) * t


def rounded_rect_alpha(x, y, x0, y0, x1, y1, r):
    # Abstand zur abgerundeten Box, 1px weiche Kante
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    d = ((x - cx) ** 2 + (y - cy) ** 2) ** 0.5 - r
    return max(0.0, min(1.0, 0.5 - d))


def render():
    px = [[(0.0, 0.0, 0.0, 0.0)] * N for _ in range(N)]
    pad, rad = 16, 112
    bars = [0.42, 0.78, 0.58, 0.95, 0.66]  # Balkenhöhen (Kanal-Pegel)
    bw, gap = 52, 22
    total = len(bars) * bw + (len(bars) - 1) * gap
    bx0 = (N - total) / 2
    base, top = 400, 112
    for y in range(N):
        for x in range(N):
            a = rounded_rect_alpha(x + 0.5, y + 0.5, pad, pad, N - pad, N - pad, rad)
            if a <= 0:
                continue
            t = y / N
            r, g, b = lerp(38, 18, t), lerp(41, 19, t), lerp(52, 24, t)
            # feine Pattern-Zeilen im Hintergrund
            if (y // 24) % 2 == 0:
                r, g, b = r + 4, g + 4, b + 5
            for i, h in enumerate(bars):
                x0 = bx0 + i * (bw + gap)
                y0 = base - (base - top) * h
                ba = rounded_rect_alpha(x + 0.5, y + 0.5, x0, y0, x0 + bw, base, 12)
                if ba > 0:
                    tt = (y - top) / (base - top)
                    cr, cg, cb = lerp(255, 232, tt), lerp(196, 96, tt), lerp(72, 40, tt)
                    r, g, b = lerp(r, cr, ba), lerp(g, cg, ba), lerp(b, cb, ba)
            # Grundlinie
            if base + 14 <= y <= base + 22 and bx0 <= x <= bx0 + total:
                r, g, b = lerp(r, 120, 0.8), lerp(g, 126, 0.8), lerp(b, 140, 0.8)
            px[y][x] = (r, g, b, a)
    return px


def downscale(px, size):
    s = N / size
    out = []
    for ty in range(size):
        row = []
        y0, y1 = int(ty * s), max(int(ty * s) + 1, int((ty + 1) * s))
        for tx in range(size):
            x0, x1 = int(tx * s), max(int(tx * s) + 1, int((tx + 1) * s))
            sr = sg = sb = sa = 0.0
            n = 0
            for yy in range(y0, y1):
                for xx in range(x0, x1):
                    r, g, b, a = px[yy][xx]
                    sr += r * a; sg += g * a; sb += b * a; sa += a
                    n += 1
            if sa > 0:
                row.append((sr / sa, sg / sa, sb / sa, sa / n))
            else:
                row.append((0, 0, 0, 0))
        out.append(row)
    return out


def rgba_bytes(img):
    b = bytearray()
    for row in img:
        for r, g, bl, a in row:
            b += bytes((int(r + 0.5), int(g + 0.5), int(bl + 0.5), int(a * 255 + 0.5)))
    return bytes(b)


def png(img):
    size = len(img)
    raw = bytearray()
    data = rgba_bytes(img)
    for y in range(size):
        raw.append(0)
        raw += data[y * size * 4:(y + 1) * size * 4]

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))


def main():
    os.makedirs(OUT, exist_ok=True)
    big = render()
    sizes = [256, 64, 48, 32, 24, 16]
    imgs = {s: downscale(big, s) for s in sizes + [128]}
    pngs = [png(imgs[s]) for s in sizes]
    ico = struct.pack("<HHH", 0, 1, len(sizes))
    off = 6 + 16 * len(sizes)
    for s, p in zip(sizes, pngs):
        ico += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(p), off)
        off += len(p)
    ico += b"".join(pngs)
    open(os.path.join(OUT, "icon.ico"), "wb").write(ico)
    open(os.path.join(OUT, "icon_128.rgba"), "wb").write(rgba_bytes(imgs[128]))
    open(os.path.join(OUT, "icon_256.png"), "wb").write(pngs[0])
    print("ok")


if __name__ == "__main__":
    main()
