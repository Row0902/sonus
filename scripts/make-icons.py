#!/usr/bin/env python3
"""Generate the Sonus icon set from code, so no binary asset is committed blindly.

Run from the repository root: `python scripts/make-icons.py`.
Writes 32x32.png, 128x128.png, 128x128@2x.png, icon.png and icon.ico under src-tauri/icons/.
"""

from __future__ import annotations

import struct
import zlib
from pathlib import Path

BACKGROUND = (11, 13, 16, 255)
ACCENT = (90, 200, 250, 255)
RADIUS_RATIO = 0.22
BAR_HEIGHTS = (0.34, 0.62, 0.46)


def rounded_alpha(x: int, y: int, size: int) -> int:
    """Return 255 inside the rounded square, 0 outside."""
    radius = max(1, int(size * RADIUS_RATIO))
    cx = min(max(x, radius), size - 1 - radius)
    cy = min(max(y, radius), size - 1 - radius)
    dx = x - cx
    dy = y - cy
    return 255 if dx * dx + dy * dy <= radius * radius else 0


def pixel(x: int, y: int, size: int) -> tuple[int, int, int, int]:
    alpha = rounded_alpha(x, y, size)
    if alpha == 0:
        return (0, 0, 0, 0)
    bar_width = max(2, size // 10)
    gap = max(1, size // 12)
    total = len(BAR_HEIGHTS) * bar_width + (len(BAR_HEIGHTS) - 1) * gap
    start = (size - total) // 2
    for index, height_ratio in enumerate(BAR_HEIGHTS):
        left = start + index * (bar_width + gap)
        height = int(size * height_ratio)
        top = (size - height) // 2
        if left <= x < left + bar_width and top <= y < top + height:
            return ACCENT
    return BACKGROUND


def encode_png(size: int) -> bytes:
    raw = bytearray()
    for y in range(size):
        raw.append(0)
        for x in range(size):
            raw.extend(pixel(x, y, size))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def encode_ico(png: bytes, size: int) -> bytes:
    header = struct.pack("<HHH", 0, 1, 1)
    width = 0 if size >= 256 else size
    entry = struct.pack("<BBBBHHII", width, width, 0, 0, 1, 32, len(png), 22)
    return header + entry + png


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    out = root / "src-tauri" / "icons"
    out.mkdir(parents=True, exist_ok=True)

    for name, size in (
        ("32x32.png", 32),
        ("128x128.png", 128),
        ("128x128@2x.png", 256),
        ("icon.png", 512),
    ):
        (out / name).write_bytes(encode_png(size))
        print(f"wrote {name} ({size}x{size})")

    (out / "icon.ico").write_bytes(encode_ico(encode_png(256), 256))
    print("wrote icon.ico (256x256)")


if __name__ == "__main__":
    main()
