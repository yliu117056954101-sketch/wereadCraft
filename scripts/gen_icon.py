#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""wereadCraft 应用图标生成器（纯 Python，无第三方库）。

设计（1024 画布、矢量 SDF 渲染、每尺寸超采样抗锯齿）：
  墨绿渐变圆角方底（护眼绿品牌色）+ 摊开的白色书页 + 琥珀色书签飘带；
  「书页 + 书签」一眼是阅读器，墨绿呼应产品默认护眼主题。

输出：
  assets/icon.ico        多尺寸图标（16/24/32/48/64/128/256，32 位 BMP 条目）
  assets/icon_64.rgba    64×64 RGBA 原始像素（eframe 窗口图标 include_bytes 用）
  assets/icon_256.png    256×256 PNG 预览图

复现：python scripts/gen_icon.py
"""
import math
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "assets")
SIZES = [16, 24, 32, 48, 64, 128, 256]
CANVAS = 1024.0


# ---------- 颜色 ----------
def hexc(h):
    h = h.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))


BG_TOP = hexc("#2F8F6B")
BG_BOTTOM = hexc("#123F32")
PAGE = hexc("#FBF8F0")
PAGE_EDGE = hexc("#E7DFCC")
LINE = hexc("#9DB5A6")
RIBBON = hexc("#F2A541")
RIBBON_DARK = hexc("#D98A2B")
SHADOW = (6, 24, 18)


def clamp(v, a=0.0, b=1.0):
    return a if v < a else (b if v > b else v)


def mix(a, b, t):
    t = clamp(t)
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))


# ---------- SDF 基元（坐标：原点左上，y 向下；负值=内部） ----------
def sd_round_box(px, py, cx, cy, hw, hh, r):
    qx = abs(px - cx) - (hw - r)
    qy = abs(py - cy) - (hh - r)
    ax = max(qx, 0.0)
    ay = max(qy, 0.0)
    return math.hypot(ax, ay) + min(max(qx, qy), 0.0) - r


def sd_convex_poly(px, py, pts, r=0.0):
    """凸多边形 SDF（顶点按顺序）；r>0 时圆角化。"""
    d = -1e9
    n = len(pts)
    for i in range(n):
        x1, y1 = pts[i]
        x2, y2 = pts[(i + 1) % n]
        ex, ey = x2 - x1, y2 - y1
        # 屏幕坐标下按顺序给顶点：外法线取 (-ey, ex) 的反方向，用符号测试保证外为正
        nx, ny = -ey, ex
        ln = math.hypot(nx, ny) or 1.0
        nx /= ln
        ny /= ln
        # 选择指向远离多边形内部的方向
        mx, my = (x1 + x2) / 2 + nx, (y1 + y2) / 2 + ny
        # 内部点用质心判断
        cx = sum(p[0] for p in pts) / n
        cy = sum(p[1] for p in pts) / n
        if (mx - cx) * nx + (my - cy) * ny < 0:
            nx, ny = -nx, -ny
        d = max(d, (px - x1) * nx + (py - y1) * ny)
    return d - r


def sd_segment(px, py, ax, ay, bx, by):
    bax, bay = bx - ax, by - ay
    pax, pay = px - ax, py - ay
    den = bax * bax + bay * bay or 1.0
    h = clamp((pax * bax + pay * bay) / den)
    return math.hypot(pax - bax * h, pay - bay * h)


def sd_triangle(px, py, a, b, c):
    # 任意三角形：点是否在内部 + 到边距离
    def cross(ox, oy, ax, ay, bx, by):
        return (ax - ox) * (by - oy) - (ay - oy) * (bx - ox)

    d1 = cross(px, py, a[0], a[1], b[0], b[1])
    d2 = cross(px, py, b[0], b[1], c[0], c[1])
    d3 = cross(px, py, c[0], c[1], a[0], a[1])
    inside = (d1 >= 0 and d2 >= 0 and d3 >= 0) or (d1 <= 0 and d2 <= 0 and d3 <= 0)
    dist = min(
        sd_segment(px, py, *a, *b),
        sd_segment(px, py, *b, *c),
        sd_segment(px, py, *c, *a),
    )
    return -dist if inside else dist


# ---------- 图形定义 ----------
def page_polys():
    # 左页 / 右页：外上角高、内侧顶边略低（摊开书的透视），中线留书脊缝
    left = [(158, 286), (492, 348), (492, 742), (158, 688)]
    right = [(866, 286), (532, 348), (532, 742), (866, 688)]
    return left, right


def book_sdf(px, py):
    left, right = page_polys()
    d = min(sd_convex_poly(px, py, left, 10), sd_convex_poly(px, py, right, 10))
    return d


def render_pixel(px, py):
    """返回 (r,g,b,a) 0..255。"""
    # 圆角方底
    d_bg = sd_round_box(px, py, 512, 512, 452, 452, 210)
    if d_bg > 2.0:
        return (0, 0, 0, 0)
    # 底色：纵向渐变 + 左上柔光
    t = clamp((py - 60.0) / (1024.0 - 120.0))
    col = mix(BG_TOP, BG_BOTTOM, t)
    glow = math.exp(-(((px - 330.0) ** 2 + (py - 280.0) ** 2) / (2 * 300.0 * 300.0)))
    col = mix(col, (255, 255, 255), 0.14 * glow)
    # 底部略暗
    dark = clamp((py - 700.0) / 320.0)
    col = mix(col, (4, 20, 15), 0.22 * dark)

    # 书下投影（软边）
    d_sh = sd_round_box(px, py, 512, 770, 372, 20, 20) - 6.0
    if d_sh < 60.0:
        sh = clamp(1.0 - d_sh / 60.0) ** 2
        col = mix(col, SHADOW, 0.38 * sh)

    # 书页（纸白，内页偏暖阴影：靠书脊略深）
    d_book = book_sdf(px, py)
    if d_book < 1.5:
        # 书脊附近轻微压暗
        spine = math.exp(-((px - 512.0) ** 2) / (2 * 46.0 * 46.0))
        pcol = mix(PAGE, PAGE_EDGE, 0.55 * spine)
        col = mix(col, pcol, clamp(0.5 - d_book / 1.5))

    # 书页文字线（左右各 3 行，最末一行短）
    if d_book < 40.0:
        lines = [
            (206, 418, 438, 418),
            (206, 490, 438, 490),
            (206, 562, 392, 562),
            (592, 418, 768, 418),
            (592, 490, 768, 490),
            (592, 562, 716, 562),
        ]
        d_line = 1e9
        for x1, y1, x2, y2 in lines:
            # 圆头粗线：宽 26
            d_line = min(d_line, sd_segment(px, py, x1, y1, x2, y2) - 13.0)
        if d_line < 1.5:
            col = mix(col, LINE, 0.9 * clamp(0.5 - d_line / 1.5))

    # 琥珀书签飘带（右页外侧，底端 V 形缺口）
    d_rib_rect = sd_round_box(px, py, 814, 430, 27, 152, 8)
    d_notch = sd_triangle(px, py, (780, 590), (848, 590), (814, 520))
    d_rib = max(d_rib_rect, -d_notch)
    # 飘带顶部略探出书页上沿（书页在 x=716 处顶边约 y=317）
    if d_rib < 1.5:
        shade = clamp((px - 786.0) / 56.0)
        rcol = mix(RIBBON, RIBBON_DARK, 0.35 * shade)
        col = mix(col, rcol, clamp(0.5 - d_rib / 1.5))

    alpha = clamp(0.5 - d_bg)
    return (int(round(col[0])), int(round(col[1])), int(round(col[2])), int(round(alpha * 255)))


def render(size):
    ss = 4 if size <= 64 else 2  # 超采样倍数
    out = bytearray(size * size * 4)
    step = CANVAS / size
    inv = 1.0 / (ss * ss)
    for y in range(size):
        for x in range(size):
            r = g = b = a = 0.0
            for sy in range(ss):
                py = (y + (sy + 0.5) / ss) * step
                for sx in range(ss):
                    px = (x + (sx + 0.5) / ss) * step
                    cr, cg, cb, ca = render_pixel(px, py)
                    if ca:
                        w = ca / 255.0
                        r += cr * w
                        g += cg * w
                        b += cb * w
                        a += w
            idx = (y * size + x) * 4
            if a > 0:
                out[idx] = int(round(r / a))
                out[idx + 1] = int(round(g / a))
                out[idx + 2] = int(round(b / a))
                out[idx + 3] = int(round(a * inv * 255))
            else:
                out[idx:idx + 4] = b"\x00\x00\x00\x00"
    return bytes(out)


def write_png(path, size, rgba):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    raw = bytearray()
    for y in range(size):
        raw.append(0)
        raw += rgba[y * size * 4:(y + 1) * size * 4]
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(bytes(raw), 9))
    png += chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def ico_entry_bmp(size, rgba):
    """ICO 内嵌 32 位 BMP：BITMAPINFOHEADER + 自底向上 BGRA + AND 掩码。"""
    hdr = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, size * size * 4, 0, 0, 0, 0)
    rows = bytearray()
    for y in range(size - 1, -1, -1):
        for x in range(size):
            r = rgba[(y * size + x) * 4]
            g = rgba[(y * size + x) * 4 + 1]
            b = rgba[(y * size + x) * 4 + 2]
            a = rgba[(y * size + x) * 4 + 3]
            rows += bytes((b, g, r, a))
    mask_row = ((size + 31) // 32) * 4
    mask = b"\x00" * (mask_row * size)
    return hdr + bytes(rows) + mask


def write_ico(path, images):
    """images: [(size, rgba)]"""
    n = len(images)
    dir_size = 6 + 16 * n
    entries = []
    blobs = []
    off = dir_size
    for size, rgba in images:
        data = ico_entry_bmp(size, rgba)
        entries.append(struct.pack("<BBBBHHII", size if size < 256 else 0, size if size < 256 else 0, 0, 0, 1, 32, len(data), off))
        blobs.append(data)
        off += len(data)
    with open(path, "wb") as f:
        f.write(struct.pack("<HHH", 0, 1, n))
        for e in entries:
            f.write(e)
        for b in blobs:
            f.write(b)


def main():
    os.makedirs(OUT, exist_ok=True)
    images = []
    for s in SIZES:
        rgba = render(s)
        images.append((s, rgba))
        print(f"rendered {s}x{s}")
        if s == 64:
            with open(os.path.join(OUT, "icon_64.rgba"), "wb") as f:
                f.write(rgba)
        if s == 256:
            write_png(os.path.join(OUT, "icon_256.png"), 256, rgba)
    write_ico(os.path.join(OUT, "icon.ico"), images)
    print("wrote", os.path.join(OUT, "icon.ico"), os.path.getsize(os.path.join(OUT, "icon.ico")), "bytes")
    print("wrote", os.path.join(OUT, "icon_256.png"))
    print("wrote", os.path.join(OUT, "icon_64.rgba"), 64 * 64 * 4, "bytes")


if __name__ == "__main__":
    main()
