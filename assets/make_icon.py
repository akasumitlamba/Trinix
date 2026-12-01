"""Generates the Trinix Ultra icon: a desk of three screens (Velixa) joined by a
glowing shared edge, with Trinix's crossing stroke over the gold home screen."""
from PIL import Image, ImageDraw, ImageFilter
S = 1024
def grad(w, h, a, b):
    g = Image.new("RGBA", (w, h))
    px = g.load()
    for y in range(h):
        for x in range(w):
            t = (x / w * 0.4 + y / h * 0.6)
            px[x, y] = tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3)) + (255,)
    return g
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
bg = grad(S, S, (22, 22, 52), (12, 12, 30))
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle((24, 24, S - 24, S - 24), radius=220, fill=255)
img.paste(bg, (0, 0), mask)
def panel(box, a, b, r=48):
    x0, y0, x1, y1 = box
    g = grad(x1 - x0, y1 - y0, a, b)
    m = Image.new("L", g.size, 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, g.size[0] - 1, g.size[1] - 1), radius=r, fill=255)
    img.paste(g, (x0, y0), m)
gold = ((250, 210, 110), (220, 150, 50))
purple = ((60, 200, 255), (120, 50, 240))
panel((170, 250, 560, 780), *gold)
panel((610, 230, 860, 490), *purple)
panel((610, 540, 860, 800), *purple)
glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(glow)
d.line((585, 260, 585, 770), fill=(80, 230, 250, 255), width=22)
glow = glow.filter(ImageFilter.GaussianBlur(14))
img.alpha_composite(glow)
d = ImageDraw.Draw(img)
d.line((585, 280, 585, 750), fill=(190, 250, 255, 255), width=10)
# Trinix crossing stroke on the home screen
d.line((250, 340, 480, 690), fill=(40, 28, 10, 235), width=46)
d.line((480, 340, 250, 690), fill=(40, 28, 10, 160), width=46)
img.save("icon-1024.png")
for s in (512, 256, 192, 144, 96, 72, 48):
    img.resize((s, s), Image.LANCZOS).save(f"icon-{s}.png")
