"""Generate DeskGadgets icon.ico (multi-size) and icon.png. Run: python gen_icon.py"""
import math, os
from PIL import Image, ImageDraw, ImageChops

OUT = os.path.dirname(os.path.abspath(__file__))
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
SS = 4

def lerp(a, b, t): return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))
def hexc(h): return tuple(int(h[i:i+2], 16) for i in (1, 3, 5))

def render(size):
    S = size * SS
    small = size <= 24
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    # rounded square, vertical gradient
    top, bot = hexc("#2A2D38"), hexc("#14151A")
    grad = Image.new("RGBA", (S, S))
    gd = ImageDraw.Draw(grad)
    for y in range(S):
        gd.line([(0, y), (S, y)], fill=lerp(top, bot, y / (S - 1)) + (255,))
    mask = Image.new("L", (S, S), 0)
    r = int(S * 0.22)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], r, fill=255)
    img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)
    if size >= 32:  # 1px light border
        d.rounded_rectangle([0, 0, S - 1, S - 1], r, outline=(255, 255, 255, 40), width=SS)

    # ring geometry
    if small:
        cx = cy = S / 2; R = S * 0.30; w = S * 0.17
    else:
        cx = cy = S * 0.37; R = S * 0.15; w = S * 0.06
        cards = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        cd = ImageDraw.Draw(cards)
        for b in ((0.10, 0.10, 0.64, 0.64), (0.52, 0.70, 0.90, 0.90)):
            cd.rounded_rectangle([v * S for v in b], S * 0.07, fill=hexc("#2E323E") + (255,),
                                 outline=(255, 255, 255, 26), width=SS)
        img = Image.alpha_composite(img, cards)
    box = [cx - R, cy - R, cx + R, cy + R]
    ring = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(ring).ellipse(box, outline=(255, 255, 255, 46), width=round(w))
    img = Image.alpha_composite(img, ring)

    # arc: 70%, start 12 o'clock clockwise; gradient mask
    arc = Image.new("L", (S, S), 0)
    ad = ImageDraw.Draw(arc)
    a0, a1 = -90, -90 + 360 * 0.70
    ad.arc(box, a0, a1, fill=255, width=round(w))
    rm = R - w / 2 + w / 2  # cap centre radius = R - w/2
    rc = R - w / 2
    for ang in (a0, a1):
        x = cx + rc * math.cos(math.radians(ang)); y = cy + rc * math.sin(math.radians(ang))
        ad.ellipse([x - w / 2, y - w / 2, x + w / 2, y + w / 2], fill=255)
    c1, c2 = hexc("#4FC3F7"), hexc("#3D7BFF")
    g = Image.new("RGBA", (S, S))
    gpx = ImageDraw.Draw(g)
    for i in range(S):  # diagonal-ish: top-left cyan -> bottom-right blue
        gpx.line([(i, 0), (i, S)], fill=lerp(c1, c2, i / (S - 1)) + (255,)) if False else None
    for y in range(S):
        gpx.line([(0, y), (S, y)], fill=lerp(c1, c2, y / (S - 1)) + (255,))
    colored = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    colored.paste(g, (0, 0), arc)
    img = Image.alpha_composite(img, colored)

    if not small:  # widget bars, lower right
        bars = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        bd = ImageDraw.Draw(bars)
        bh = S * 0.04
        for yy, col, wf in ((0.752, "#4CD964", 0.26), (0.818, "#FFB830", 0.17)):
            x0 = S * 0.56; x1 = x0 + S * wf; y0 = S * yy
            bd.rounded_rectangle([x0, y0, x1, y0 + bh], bh / 2, fill=hexc(col) + (255,))
        img = Image.alpha_composite(img, bars)
    return img.resize((size, size), Image.LANCZOS)

imgs = {s: render(s) for s in SIZES}
imgs[256].save(os.path.join(OUT, "icon.png"))
big = imgs[256]
big.save(os.path.join(OUT, "icon.ico"), format="ICO", sizes=[(s, s) for s in SIZES],
         append_images=[imgs[s] for s in SIZES if s != 256])
