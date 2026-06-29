"""占位图标：v0.6 阶段用 Pillow 生成 32/128/256 PNG + .ico 与 .icns 占位。

实际发布前请替换为正式品牌图。运行：
    python scripts/gen_icons.py
"""
from __future__ import annotations

import struct
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "crates" / "tauri-app" / "icons"
OUT.mkdir(parents=True, exist_ok=True)


def make_png(size: int) -> bytes:
    """生成纯蓝色 1024x1024 PNG（无外部依赖）。"""
    import zlib

    width = height = size
    raw = b""
    for y in range(height):
        raw += b"\x00"  # filter byte
        for x in range(width):
            # 蓝→紫渐变
            r = int(60 + (x / width) * 100)
            g = int(80 + (y / height) * 80)
            b = int(200 - (x / width) * 40)
            a = 255
            raw += bytes([r, g, b, a])

    def chunk(t: bytes, d: bytes) -> bytes:
        crc = zlib.crc32(t + d) & 0xFFFFFFFF
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", crc)

    sig = b"\x89PNG\r\n\x1a\n"
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(raw, 9)
    return sig + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def make_ico(sizes_png: list[tuple[int, bytes]]) -> bytes:
    """拼一个多尺寸 .ico 容器。"""
    header = struct.pack("<HHH", 0, 1, len(sizes_png))
    offset = 6 + 16 * len(sizes_png)
    entries = b""
    blobs = b""
    for size, png in sizes_png:
        w = size if size < 256 else 0
        h = size if size < 256 else 0
        entries += struct.pack(
            "<BBBBHHII",
            w,
            h,
            0,  # color
            0,  # reserved
            1,  # planes
            32,  # bpp
            len(png),
            offset,
        )
        offset += len(png)
        blobs += png
    return header + entries + blobs


def main() -> None:
    sizes = [32, 128, 256, 512]
    pngs: dict[int, bytes] = {}
    for s in sizes:
        pngs[s] = make_png(s)
        (OUT / f"{s}x{s}.png").write_bytes(pngs[s])
        if s == 128:
            (OUT / f"{s}x{s}@2x.png").write_bytes(make_png(s * 2))
    (OUT / "icon.png").write_bytes(pngs[256])
    # .ico 含 16/32/48/64/128/256（按需生成）
    ico_sizes = [16, 32, 48, 64, 128, 256]
    ico_pngs = {s: make_png(s) for s in ico_sizes}
    (OUT / "icon.ico").write_bytes(
        make_ico([(s, ico_pngs[s]) for s in ico_sizes])
    )
    # macOS .icns 占位：用 png 头伪装（实际打包时需 iconutil / icns 工具）
    (OUT / "icon.icns").write_bytes(pngs[512])
    print(f"generated icons in {OUT}")


if __name__ == "__main__":
    main()
