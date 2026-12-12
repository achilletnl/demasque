"""Icônes des applis Prisme (verre sur dégradé), aux 5 densités Android.

Usage : python3 icones.py <clavier|web> <dossier res>
"""
from PIL import Image, ImageDraw, ImageFilter
import math, os, sys

S = 1024
PALETTES = {
    "clavier": [(20, 60, 190), (0, 170, 200), (110, 40, 200), (40, 210, 170)],
    "web": [(255, 120, 60), (240, 60, 120), (70, 110, 250), (255, 190, 80)],
}


def lerp(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def fond(pal):
    small = Image.new("RGB", (128, 128))
    px = small.load()
    for y in range(128):
        for x in range(128):
            u, v = x / 128, y / 128
            a = 0.5 + 0.5 * math.sin(u * 3.2 + v * 1.3)
            b = 0.5 + 0.5 * math.sin(v * 3.0 - u * 0.8 + 1.0)
            px[x, y] = lerp(lerp(pal[0], pal[1], a), lerp(pal[2], pal[3], a), b)
    img = small.resize((S, S), Image.BICUBIC).convert("RGBA")
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=230, fill=255)
    img.putalpha(mask)
    return img, mask


def verre(img, mask, box, radius):
    x0, y0, x1, y1 = box
    sh = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(sh).rounded_rectangle([x0, y0 + 30, x1, y1 + 30], radius=radius, fill=(0, 0, 0, 80))
    sh = sh.filter(ImageFilter.GaussianBlur(30))
    img = Image.alpha_composite(img, Image.composite(sh, Image.new("RGBA", (S, S)), mask))
    g = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(g)
    d.rounded_rectangle(box, radius=radius, fill=(255, 255, 255, 64))
    d.rounded_rectangle(box, radius=radius, outline=(255, 255, 255, 210), width=12)
    img = Image.alpha_composite(img, g)
    hl = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(hl).ellipse([x0 + 40, y0 + 20, x0 + (x1 - x0) * 0.55, y0 + (y1 - y0) * 0.28], fill=(255, 255, 255, 110))
    return Image.alpha_composite(img, hl.filter(ImageFilter.GaussianBlur(28)))


def clavier(img, mask):
    img = verre(img, mask, (170, 250, 854, 774), 110)
    d = ImageDraw.Draw(img)
    kw, kh, gap = 92, 92, 26
    rows = [5, 5, 3]
    for r, n in enumerate(rows):
        total = n * kw + (n - 1) * gap
        x = 512 - total // 2
        y = 330 + r * (kh + gap)
        for i in range(n):
            w = kw if not (r == 2 and i == 1) else kw * 2 + gap
            if r == 2:
                x = 512 - (kw * 4 + gap * 3) // 2 + [0, kw + gap, kw * 3 + gap * 3][i]
            d.rounded_rectangle([x, y, x + w, y + kh], radius=26, fill=(255, 255, 255, 235))
            if r != 2:
                x += kw + gap
    return img


def web(img, mask):
    cx, cy, r = 512, 512, 300
    img = verre(img, mask, (cx - r, cy - r, cx + r, cy + r), r)
    d = ImageDraw.Draw(img)
    c = (255, 255, 255, 240)
    d.ellipse([cx - 210, cy - 210, cx + 210, cy + 210], outline=c, width=26)
    d.ellipse([cx - 95, cy - 210, cx + 95, cy + 210], outline=c, width=22)
    d.line([cx - 210, cy, cx + 210, cy], fill=c, width=22)
    d.line([cx - 185, cy - 100, cx + 185, cy - 100], fill=c, width=18)
    d.line([cx - 185, cy + 100, cx + 185, cy + 100], fill=c, width=18)
    return img


def main():
    kind, out = sys.argv[1], sys.argv[2]
    img, mask = fond(PALETTES[kind])
    img = {"clavier": clavier, "web": web}[kind](img, mask)
    img.putalpha(Image.composite(img.getchannel("A"), Image.new("L", (S, S), 0), mask))
    for name, sz in [("mdpi", 48), ("hdpi", 72), ("xhdpi", 96), ("xxhdpi", 144), ("xxxhdpi", 192)]:
        dd = os.path.join(out, f"mipmap-{name}")
        os.makedirs(dd, exist_ok=True)
        img.resize((sz, sz), Image.LANCZOS).save(os.path.join(dd, "ic_launcher.png"))
    img.resize((256, 256), Image.LANCZOS).save(os.path.join(out, "..", f"icone-{kind}.png"))


main()
