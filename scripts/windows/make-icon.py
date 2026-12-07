#!/usr/bin/env python3
"""Makes apps/desktop/bundle/Ore.ico, the icon Ore's Windows program carries, from the Mac app's
AppIcon.icns, with macOS's own iconutil and sips. Bitmaps from 16 to 128 px, which Rune loads for
each window at the size it shows, and a PNG at 256 px for Explorer's largest views.

Run it on a Mac again whenever AppIcon.icns changes, and commit what it writes.
"""

import os
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ICNS = os.path.join(ROOT, "apps/desktop/bundle/AppIcon.icns")
ICO = os.path.join(ROOT, "apps/desktop/bundle/Ore.ico")

BITMAPS = [16, 20, 24, 32, 40, 48, 64, 96, 128]
PNG_SIZE = 256


def decode_png(data):
    """Width, height and rows of RGBA bytes, from an 8-bit RGB or RGBA PNG without interlacing."""
    assert data[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG"
    pos, idat, header = 8, b"", None
    while pos < len(data):
        (length,) = struct.unpack(">I", data[pos : pos + 4])
        kind = data[pos + 4 : pos + 8]
        body = data[pos + 8 : pos + 8 + length]
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat += body
        pos += 12 + length
    width, height, depth, colour, _, _, interlace = header
    assert depth == 8 and colour in (2, 6) and interlace == 0, f"unexpected PNG: {header}"
    channels = 4 if colour == 6 else 3
    raw = zlib.decompress(idat)
    stride = width * channels
    rows, previous, at = [], bytearray(stride), 0
    for _ in range(height):
        kind, line = raw[at], bytearray(raw[at + 1 : at + 1 + stride])
        at += 1 + stride
        for i in range(stride):
            left = line[i - channels] if i >= channels else 0
            up = previous[i]
            corner = previous[i - channels] if i >= channels else 0
            if kind == 1:
                line[i] = (line[i] + left) & 0xFF
            elif kind == 2:
                line[i] = (line[i] + up) & 0xFF
            elif kind == 3:
                line[i] = (line[i] + (left + up) // 2) & 0xFF
            elif kind == 4:
                guess = left + up - corner
                pa, pb, pc = abs(guess - left), abs(guess - up), abs(guess - corner)
                nearest = left if pa <= pb and pa <= pc else up if pb <= pc else corner
                line[i] = (line[i] + nearest) & 0xFF
        previous = line
        if channels == 3:
            line = bytearray(b"".join(bytes(line[i : i + 3]) + b"\xff" for i in range(0, stride, 3)))
        rows.append(bytes(line))
    return width, height, rows


def bitmap(width, height, rows):
    """An icon directory's 32-bit DIB: BGRA rows bottom up, then a mask with transparent pixels set."""
    pixels = bytearray()
    for row in reversed(rows):
        for i in range(0, len(row), 4):
            r, g, b, a = row[i : i + 4]
            pixels += bytes((b, g, r, a))
    mask_stride = (width + 31) // 32 * 4
    mask = bytearray()
    for row in reversed(rows):
        line = bytearray(mask_stride)
        for x in range(width):
            if row[x * 4 + 3] == 0:
                line[x // 8] |= 0x80 >> (x % 8)
        mask += line
    header = struct.pack("<IiiHHIIiiII", 40, width, height * 2, 1, 32, 0, len(pixels) + len(mask), 0, 0, 0, 0)
    return header + bytes(pixels) + bytes(mask)


def png_at(size, iconset, scratch):
    """The iconset's PNG at `size` px, or sips' resize of the next larger one it has."""
    names = {}
    for name in os.listdir(iconset):
        points = int(name.removeprefix("icon_").split("x")[0])
        names[points * 2 if "@2x" in name else points] = name
    if size in names:
        return open(os.path.join(iconset, names[size]), "rb").read()
    larger = min(s for s in names if s > size)
    out = os.path.join(scratch, f"{size}.png")
    subprocess.run(["sips", "-z", str(size), str(size), os.path.join(iconset, names[larger]), "--out", out],
                   check=True, stdout=subprocess.DEVNULL)
    return open(out, "rb").read()


def main():
    with tempfile.TemporaryDirectory() as scratch:
        iconset = os.path.join(scratch, "AppIcon.iconset")
        subprocess.run(["iconutil", "-c", "iconset", ICNS, "-o", iconset], check=True)
        images = []
        for size in BITMAPS:
            width, height, rows = decode_png(png_at(size, iconset, scratch))
            assert (width, height) == (size, size), f"{size} px came out {width}×{height}"
            images.append((size, bitmap(width, height, rows)))
        images.append((PNG_SIZE, png_at(PNG_SIZE, iconset, scratch)))
    offset = 6 + 16 * len(images)
    directory, bodies = bytearray(struct.pack("<HHH", 0, 1, len(images))), bytearray()
    for size, body in images:
        side = 0 if size >= 256 else size
        directory += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(body), offset + len(bodies))
        bodies += body
    with open(ICO, "wb") as out:
        out.write(directory + bodies)
    print(f"wrote {os.path.relpath(ICO, ROOT)}: {', '.join(str(s) for s, _ in images)} px", file=sys.stderr)


if __name__ == "__main__":
    main()
