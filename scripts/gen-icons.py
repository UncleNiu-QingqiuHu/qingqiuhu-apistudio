"""生成青丘湖 ApiStudio 应用图标（SVG 与 PNG 各档、多尺寸 ICO/ICNS、Windows 安装器配图）。

设计：沿用 qingqiuhu-linkforge 的图标语言——青绿到深青的对角渐变圆角方形底板铺满画布、左上叠
柔和高光，保证在桌面快捷方式、任务栏与安装器向导中占满图标槽位、不因透明留白显得偏小；中央主体
为白色双旋涡与四角星标识（取自 Iconify thesvg:new-api，MIT 许可），整体白色直接落在青色底板上。

用法：python scripts/gen-icons.py
依赖：Pillow（仅生成图标时需要，不进入运行时依赖）
"""

import io
import math
import re
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
ICON_DIR = ROOT / "src-tauri" / "icons"
LOGO_SVG = ROOT / "public" / "logo.svg"

# 双旋涡 + 四角星标识原始画布与三条路径（来自 Iconify thesvg:new-api，MIT 许可，见 README 许可说明）
SRC_W, SRC_H = 24.0, 24.0
GLYPH_PATHS = (
    'M23.078 16.34c-.506 1.323-1.198 2.519-2.117 3.562c-2.378 2.696-5.374 4.057-8.971 4.098a.04.04 0 0 1-.024-.01a.04.04 0 0 1-.013-.023a.04.04 0 0 1 .003-.025a.04.04 0 0 1 .019-.019c1.886-.779 3.454-1.973 4.625-3.639a10.15 10.15 0 0 0 1.626-3.677c.217-.98.33-1.955.282-2.942c-.048-1.018-.152-1.601-.484-2.565c-.386-1.12-.915-2.16-1.627-3.089c-.883-1.154-1.876-1.87-2.9-2.779c-.995-.88-2.19-2.623-1.059-3.754q.576-.575 1.838-.621c2.478-.09 5.011 1.636 6.597 3.453c.75.86 1.38 1.798 1.865 2.837q.73 1.56.978 3.246c.133.915.117 1.441.092 2.365a10.8 10.8 0 0 1-.73 3.582',
    'M11.86.01a.04.04 0 0 1 .009.049a.04.04 0 0 1-.018.018C9.964.856 8.396 2.05 7.225 3.716a10.15 10.15 0 0 0-1.626 3.678c-.217.979-.33 1.955-.283 2.941c.049 1.018.154 1.601.486 2.565c.385 1.12.914 2.16 1.626 3.088c.883 1.154 1.876 1.872 2.9 2.78c.995.88 2.19 2.622 1.059 3.753q-.577.577-1.838.622c-2.478.089-5.011-1.636-6.597-3.454c-.75-.86-1.38-1.797-1.865-2.837a11.6 11.6 0 0 1-.978-3.246c-.133-.914-.117-1.44-.091-2.364c.034-1.225.284-2.416.73-3.582c.504-1.323 1.197-2.52 2.116-3.562C5.241 1.402 8.238.04 11.835 0q.014 0 .024.01z',
    'm8.721 11.903l2.455-.708l.72-2.48a.066.066 0 0 1 .127.002l.58 2.26q1.164.655 2.622.956a.05.05 0 0 1 .028.075a.05.05 0 0 1-.024.019l-2.382.709a.16.16 0 0 0-.109.108l-.72 2.444a.034.034 0 0 1-.031.027a.034.034 0 0 1-.034-.024l-.713-2.395a.18.18 0 0 0-.128-.128l-2.39-.705a.084.084 0 0 1-.044-.13a.1.1 0 0 1 .043-.03',
)

# 圆角沿用统一比例：圆角方形铺满画布；白色标识高度占画布 330/512
CORNER_RATIO = 120.0 / 512.0
MARK_HEIGHT = 330.0

# 底板配色与高光参数取自 qingqiuhu-linkforge 的 scripts/gen-icons.py：
# 左上 (45,164,168) 沿对角线渐变到右下 (0,86,90)，左上 (260,120) 处叠一层柔和高光
BG_START = (45, 164, 168)
BG_END = (0, 86, 90)
GLOW_COLOR = (200, 246, 247)
GLOW_CENTER = (260, 120)
GLOW_RADIUS = 640
GLOW_STRENGTH = 85
GLOW_BLUR = 46
GLYPH_FILL = (0xFF, 0xFF, 0xFF)
# 高光经高斯模糊后的径向透明度采样（相对半径 → 不透明度），供 SVG 径向渐变对齐栅格母版
GLOW_OPACITY = (
    (0.000, 0.2745),
    (0.0625, 0.2667),
    (0.125, 0.2441),
    (0.188, 0.2188),
    (0.250, 0.1874),
    (0.312, 0.1582),
    (0.406, 0.1234),
    (0.500, 0.0866),
    (0.625, 0.0510),
    (0.750, 0.0235),
    (0.875, 0.0059),
    (1.000, 0.0),
)


def _tokenize(d):
    for m in re.finditer(r"[a-zA-Z]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?", d):
        tok = m.group(0)
        yield tok if tok.isalpha() else float(tok)


def _cubic(p0, p1, p2, p3, n=24):
    out = []
    for i in range(1, n + 1):
        t = i / n
        mt = 1 - t
        out.append(
            (
                mt ** 3 * p0[0] + 3 * mt * mt * t * p1[0] + 3 * mt * t * t * p2[0] + t ** 3 * p3[0],
                mt ** 3 * p0[1] + 3 * mt * mt * t * p1[1] + 3 * mt * t * t * p2[1] + t ** 3 * p3[1],
            )
        )
    return out


def _quad(p0, p1, p2, n=16):
    out = []
    for i in range(1, n + 1):
        t = i / n
        mt = 1 - t
        out.append(
            (
                mt * mt * p0[0] + 2 * mt * t * p1[0] + t * t * p2[0],
                mt * mt * p0[1] + 2 * mt * t * p1[1] + t * t * p2[1],
            )
        )
    return out


def _arc(ox, oy, rx, ry, phi_deg, large, sweep, x, y):
    """Svg 椭圆弧按端点参数化展平为折线（每段不超过 15 度）。"""
    if rx == 0 or ry == 0:
        return [(x, y)]
    phi = math.radians(phi_deg % 360.0)
    cosp, sinp = math.cos(phi), math.sin(phi)
    dx2, dy2 = (ox - x) / 2.0, (oy - y) / 2.0
    x1p = cosp * dx2 + sinp * dy2
    y1p = -sinp * dx2 + cosp * dy2
    rx, ry = abs(rx), abs(ry)
    lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
    if lam > 1:
        rx *= math.sqrt(lam)
        ry *= math.sqrt(lam)
    num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p
    den = rx * rx * y1p * y1p + ry * ry * x1p * x1p
    coef = math.sqrt(max(0.0, num / den)) if den else 0.0
    if bool(large) == bool(sweep):
        coef = -coef
    cxp = coef * rx * y1p / ry if ry else 0.0
    cyp = -coef * ry * x1p / rx if rx else 0.0
    cx = cosp * cxp - sinp * cyp + (ox + x) / 2.0
    cy = sinp * cxp + cosp * cyp + (oy + y) / 2.0

    def ang(ux, uy, vx, vy):
        dot = ux * vx + uy * vy
        norm = math.hypot(ux, uy) * math.hypot(vx, vy)
        if norm == 0:
            return 0.0
        a = math.acos(max(-1.0, min(1.0, dot / norm)))
        if ux * vy - uy * vx < 0:
            a = -a
        return a

    ux, uy = (x1p - cxp) / rx, (y1p - cyp) / ry
    vx, vy = (-x1p - cxp) / rx, (-y1p - cyp) / ry
    theta1 = ang(1.0, 0.0, ux, uy)
    dtheta = ang(ux, uy, vx, vy)
    if not sweep and dtheta > 0:
        dtheta -= 2 * math.pi
    elif sweep and dtheta < 0:
        dtheta += 2 * math.pi
    steps = max(2, int(math.ceil(abs(dtheta) / (math.pi / 12.0))))
    pts = []
    for k in range(1, steps + 1):
        t = theta1 + dtheta * k / steps
        px = cx + rx * math.cos(t) * cosp - ry * math.sin(t) * sinp
        py = cy + rx * math.cos(t) * sinp + ry * math.sin(t) * cosp
        pts.append((px, py))
    return pts


def parse_path(d):
    """把 SVG 路径（M/L/H/V/C/S/Q/A/Z 及相对形式）展平为若干多边形子路径。"""
    toks = list(_tokenize(d))
    i = 0
    subpaths = []
    cur = [(0.0, 0.0)]
    last_c2 = None
    cmd = None

    def num():
        nonlocal i
        v = toks[i]
        i += 1
        return v

    def flush():
        nonlocal cur
        if len(cur) > 2:
            subpaths.append(cur)
        cur = [cur[-1]]

    while i < len(toks):
        if isinstance(toks[i], str):
            cmd = toks[i]
            i += 1
        rel = cmd.islower()
        c = cmd.upper()
        if c == "Z":
            cur.append(cur[0])
            flush()
            last_c2 = None
            cmd = None
            continue
        if c == "M":
            x, y = num(), num()
            if rel:
                x += cur[-1][0]
                y += cur[-1][1]
            flush()
            cur = [(x, y)]
            last_c2 = None
            cmd = "l" if rel else "L"
            continue
        ox, oy = cur[-1]
        if c == "L":
            x, y = num(), num()
            cur.append((ox + x, oy + y) if rel else (x, y))
            last_c2 = None
        elif c == "H":
            x = num()
            cur.append((ox + x if rel else x, oy))
            last_c2 = None
        elif c == "V":
            y = num()
            cur.append((ox, oy + y if rel else y))
            last_c2 = None
        elif c in ("C", "S"):
            if c == "C":
                x1, y1, x2, y2, x, y = (num() for _ in range(6))
                if rel:
                    x1 += ox; y1 += oy; x2 += ox; y2 += oy; x += ox; y += oy
            else:
                x2, y2, x, y = (num() for _ in range(4))
                if rel:
                    x2 += ox; y2 += oy; x += ox; y += oy
                if last_c2 is None:
                    x1, y1 = ox, oy
                else:
                    x1, y1 = 2 * ox - last_c2[0], 2 * oy - last_c2[1]
            cur.extend(_cubic((ox, oy), (x1, y1), (x2, y2), (x, y)))
            last_c2 = (x2, y2)
        elif c == "Q":
            x1, y1, x, y = (num() for _ in range(4))
            if rel:
                x1 += ox; y1 += oy; x += ox; y += oy
            cur.extend(_quad((ox, oy), (x1, y1), (x, y)))
            last_c2 = None
        elif c == "A":
            rx, ry, rot, large, sweep, x, y = (num() for _ in range(7))
            if rel:
                x += ox; y += oy
            cur.extend(_arc(ox, oy, rx, ry, rot, int(large), int(sweep), x, y))
            last_c2 = None
        else:
            raise ValueError(f"unsupported path command {cmd!r}")
    flush()
    return subpaths


_GLYPH_POLYS = None


def _glyph_bbox():
    global _GLYPH_POLYS
    if _GLYPH_POLYS is None:
        _GLYPH_POLYS = [sp for d in GLYPH_PATHS for sp in parse_path(d)]
    xs = [x for sp in _GLYPH_POLYS for x, _ in sp]
    ys = [y for sp in _GLYPH_POLYS for _, y in sp]
    return _GLYPH_POLYS, min(xs), min(ys), max(xs), max(ys)


def _mark_transform(W):
    """512 画布内把白色标识按外接框等比放大到高 MARK_HEIGHT 并居中，再按母版倍率换算。"""
    k = W / 512.0
    _, minx, miny, maxx, maxy = _glyph_bbox()
    s = MARK_HEIGHT / (maxy - miny)
    tx = 256.0 - (minx + maxx) / 2.0 * s
    ty = 256.0 - (miny + maxy) / 2.0 * s
    return lambda p: ((tx + p[0] * s) * k, (ty + p[1] * s) * k)


def _vertical_palette(top, bottom):
    return [
        tuple(int(round(top[i] + (bottom[i] - top[i]) * (k / 4095.0))) for i in range(3))
        for k in range(4096)
    ]


def render_master(size=1024):
    """渲染不带缩放的方形母版（RGBA，圆角外透明）。"""
    W = size
    SS = 4
    S = W * SS
    tr = _mark_transform(W)
    polys, *_ = _glyph_bbox()
    glyph_polys = [[(x * SS, y * SS) for x, y in (tr(p) for p in sp)] for sp in polys]

    # 圆角底板遮罩
    tile_mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(tile_mask).rounded_rectangle(
        [0, 0, S - 1, S - 1], radius=int(round(S * CORNER_RATIO)), fill=255
    )
    tile_mask = tile_mask.resize((W, W), Image.LANCZOS)

    # 标识遮罩：子路径按奇偶规则异或，内部镂空自然透出底色
    def poly_mask(polys):
        acc = Image.new("L", (S, S), 0)
        for poly in polys:
            layer = Image.new("L", (S, S), 0)
            ImageDraw.Draw(layer).polygon(poly, fill=255)
            acc = ImageChops.difference(acc, layer)
        return acc.resize((W, W), Image.LANCZOS)

    glyph_mask = poly_mask(glyph_polys)

    # 底板：左上→右下对角青绿渐变 + 左上柔和高光（同 linkforge）
    lut = _vertical_palette(BG_START, BG_END)
    grad = Image.new("RGB", (W, W))
    row_bytes = bytearray()
    den = 2.0 * (W - 1)
    for y in range(W):
        row = bytearray(W * 3)
        for x in range(W):
            r, g, b = lut[int((x + y) / den * 4095)]
            o = x * 3
            row[o] = r
            row[o + 1] = g
            row[o + 2] = b
        row_bytes.extend(row)
    grad.frombytes(bytes(row_bytes))

    u = W / 1024.0
    hi = Image.new("L", (W, W), 0)
    hdraw = ImageDraw.Draw(hi)
    cx, cy, gr = GLOW_CENTER[0] * u, GLOW_CENTER[1] * u, GLOW_RADIUS * u
    for r in range(int(gr), 0, -max(1, int(4 * u))):
        a = int(GLOW_STRENGTH * (1 - r / gr) ** 1.9)
        hdraw.ellipse([cx - r, cy - r, cx + r, cy + r], fill=a)
    glow = hi.filter(ImageFilter.GaussianBlur(GLOW_BLUR * u))
    tile = Image.composite(Image.new("RGB", (W, W), GLOW_COLOR), grad, glow)

    # 白色标识
    tile = Image.composite(Image.new("RGB", (W, W), GLYPH_FILL), tile, glyph_mask)

    tile = tile.convert("RGBA")
    tile.putalpha(tile_mask)
    return tile


def downsample(master, size):
    return master.resize((size, size), Image.LANCZOS)


def build_ico(images):
    """按 32 位 BMP 内嵌写 ICO（16~256 全用 BMP，兼容 NSIS 与旧资源工具）。"""
    entries = []
    payloads = []
    offset = 6 + 16 * len(images)
    for size, im in images:
        rgba = im.convert("RGBA")
        w = h = size
        raw = bytearray()
        px = rgba.load()
        for y in range(h - 1, -1, -1):
            for x in range(w):
                r, g, b, a = px[x, y]
                raw += bytes((b, g, r, a))
        and_row = ((w + 31) // 32) * 4
        and_mask = bytes(and_row * h)
        dib = bytearray()
        dib += (40).to_bytes(4, "little")
        dib += w.to_bytes(4, "little", signed=True)
        dib += (h * 2).to_bytes(4, "little", signed=True)
        dib += (1).to_bytes(2, "little")
        dib += (32).to_bytes(2, "little")
        dib += (0).to_bytes(4, "little")
        dib += len(raw).to_bytes(4, "little")
        dib += (0).to_bytes(4, "little") * 4
        dib += raw
        dib += and_mask
        payloads.append(bytes(dib))
        entries.append((size, len(dib)))

    out = bytearray()
    out += (0).to_bytes(2, "little") + (1).to_bytes(2, "little") + len(entries).to_bytes(2, "little")
    for (size, length), payload in zip(entries, payloads):
        entry = bytearray()
        entry += bytes((0 if size >= 256 else size, 0 if size >= 256 else size, 0, 0))
        entry += (1).to_bytes(2, "little") + (32).to_bytes(2, "little")
        entry += length.to_bytes(4, "little") + offset.to_bytes(4, "little")
        out += entry
        offset += length
    for payload in payloads:
        out += payload
    return bytes(out)


def _png_bytes(im):
    buf = io.BytesIO()
    im.save(buf, format="PNG")
    return buf.getvalue()


def build_icns(master):
    """写 PNG 载荷的 ICNS（icp4~icp6 与 ic07~ic14，覆盖 16pt~512pt@2x）。"""
    rep = {
        "icp4": 16,
        "icp5": 32,
        "icp6": 64,
        "ic07": 128,
        "ic08": 256,
        "ic09": 512,
        "ic10": 1024,
        "ic11": 32,
        "ic12": 64,
        "ic13": 256,
        "ic14": 512,
    }
    chunks = []
    cache = {}
    for typ, size in rep.items():
        if size not in cache:
            cache[size] = _png_bytes(master if size == 1024 else downsample(master, size))
        chunks.append(typ.encode("ascii") + (len(cache[size]) + 8).to_bytes(4, "big") + cache[size])
    total = 8 + sum(len(c) for c in chunks)
    return b"icns" + total.to_bytes(4, "big") + b"".join(chunks)


def _vertical_gradient(size, top, bottom):
    w, h = size
    im = Image.new("RGB", size)
    px = im.load()
    for y in range(h):
        t = y / (h - 1)
        color = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
        for x in range(w):
            px[x, y] = color
    return im


def write_installer_images(master):
    """NSIS / WiX 向导配图：沿用品牌青绿竖向渐变底板与白底右侧图标版式。"""
    teal_top, teal_bottom = BG_START, BG_END
    white = (255, 255, 255)

    white_specs = (
        ("installer-header.bmp", (150, 57), 44),
        ("wix-banner.bmp", (493, 58), 46),
    )
    for name, size, icon_size in white_specs:
        canvas = Image.new("RGB", size, white)
        margin = 10 if name == "installer-header.bmp" else 16
        x = size[0] - margin - icon_size
        y = (size[1] - icon_size) // 2
        icon = downsample(master, icon_size)
        canvas.paste(icon, (x, y), icon)
        canvas.save(ICON_DIR / name)
        print("wrote", name, size)

    teal_specs = (
        ("installer-sidebar.bmp", (164, 314), 118),
        ("wix-dialog.bmp", (493, 312), 150),
    )
    for name, size, icon_size in teal_specs:
        canvas = _vertical_gradient(size, teal_top, teal_bottom)
        icon = downsample(master, icon_size)
        x = (size[0] - icon_size) // 2
        y = (size[1] - icon_size) // 2
        canvas.paste(icon, (x, y), icon)
        canvas.save(ICON_DIR / name)
        print("wrote", name, size)


def write_logo_svg():
    tr = _mark_transform(512)
    tx = tr((0.0, 0.0))[0]
    ty = tr((0.0, 0.0))[1]
    _, minx, miny, maxx, maxy = _glyph_bbox()
    s = MARK_HEIGHT / (maxy - miny)
    glow_hex = f"#{GLOW_COLOR[0]:02x}{GLOW_COLOR[1]:02x}{GLOW_COLOR[2]:02x}"
    glow_stops = "\n".join(
        f'      <stop offset="{int(round(off * 1000)) / 10}%" stop-color="{glow_hex}" stop-opacity="{op:.4f}" />'
        for off, op in GLOW_OPACITY
    )
    paths_svg = "\n".join(f'    <path d="{d}" />' for d in GLYPH_PATHS)
    svg = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="512" height="512" role="img" aria-label="青丘湖 API Studio">
  <defs>
    <!-- 同一套图标语言：圆角底板铺满画布，底色与高光同 qingqiuhu-linkforge（青绿对角渐变 + 左上柔和光斑） -->
    <!-- 中央为白色双旋涡与四角星标识（Iconify thesvg:new-api，MIT 许可） -->
    <linearGradient id="tileBg" x1="0" y1="0" x2="512" y2="512" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#{BG_START[0]:02x}{BG_START[1]:02x}{BG_START[2]:02x}" />
      <stop offset="1" stop-color="#{BG_END[0]:02x}{BG_END[1]:02x}{BG_END[2]:02x}" />
    </linearGradient>
    <radialGradient id="tileGlow" gradientUnits="userSpaceOnUse" cx="{GLOW_CENTER[0] // 2}" cy="{GLOW_CENTER[1] // 2}" r="{GLOW_RADIUS // 2}">
{glow_stops}
    </radialGradient>
  </defs>

  <rect width="512" height="512" rx="120" fill="url(#tileBg)" />
  <rect width="512" height="512" rx="120" fill="url(#tileGlow)" />

  <g transform="translate({tx:.2f} {ty:.2f}) scale({s:.4f})" fill="#fff" fill-rule="evenodd">
{paths_svg}
  </g>
</svg>
"""
    LOGO_SVG.parent.mkdir(parents=True, exist_ok=True)
    LOGO_SVG.write_text(svg, encoding="utf-8", newline="\n")
    print("wrote", LOGO_SVG.relative_to(ROOT))


def main():
    ICON_DIR.mkdir(parents=True, exist_ok=True)
    master = render_master(1024)

    png_sizes = {
        1024: None,  # 仅用于 ICNS 最高档，不单独落盘
        512: "icon.png",
        284: "Square284x284Logo.png",
        310: "Square310x310Logo.png",
        256: "128x128@2x.png",
        150: "Square150x150Logo.png",
        142: "Square142x142Logo.png",
        128: "128x128.png",
        107: "Square107x107Logo.png",
        89: "Square89x89Logo.png",
        71: "Square71x71Logo.png",
        64: "64x64.png",
        50: "StoreLogo.png",
        44: "Square44x44Logo.png",
        32: "32x32.png",
        30: "Square30x30Logo.png",
    }
    for size, name in png_sizes.items():
        if name is None:
            continue
        im = master if size == 1024 else downsample(master, size)
        im.save(ICON_DIR / name)
        print("wrote", name, im.size)

    ico_sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [(s, downsample(master, s)) for s in ico_sizes]
    (ICON_DIR / "icon.ico").write_bytes(build_ico(frames))
    print("wrote icon.ico", len(frames), "entries")

    (ICON_DIR / "icon.icns").write_bytes(build_icns(master))
    print("wrote icon.icns", (ICON_DIR / "icon.icns").stat().st_size, "bytes")

    write_installer_images(master)
    write_logo_svg()


if __name__ == "__main__":
    main()
