# Draws packaging/icons/icon_*.png and editify.ico: python3 scripts/make-icon.py packaging/icons
import sys
from PIL import Image, ImageDraw, ImageChops
S = 4            # supersampling
N = 1024 * S
def px(v): return int(v * S)
img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
# macOS icon grid: 824 px rounded square centred on a 1024 canvas.
m = (1024 - 824) / 2
d.rounded_rectangle([px(m), px(m), px(1024 - m), px(1024 - m)], radius=px(185), fill=(14, 14, 16, 255))
# White disc.
c, r = 512, 300
disc = Image.new("L", (N, N), 0)
ImageDraw.Draw(disc).ellipse([px(c - r), px(c - r), px(c + r), px(c + r)], fill=255)
# Black plus with rounded ends.
plus = Image.new("L", (N, N), 0)
p = ImageDraw.Draw(plus)
arm, w = 178, 76
p.rounded_rectangle([px(c - w/2), px(c - arm), px(c + w/2), px(c + arm)], radius=px(w/2), fill=255)
p.rounded_rectangle([px(c - arm), px(c - w/2), px(c + arm), px(c + w/2)], radius=px(w/2), fill=255)
# Diagonal "cut" through the plus: a thin gap, and the lower half nudged along it.
cut = Image.new("L", (N, N), 0)
g = 13
ImageDraw.Draw(cut).polygon([(px(c - 400 - g), px(c + 400 - g)), (px(c + 400 - g), px(c - 400 - g)),
                             (px(c + 400 + g), px(c - 400 + g)), (px(c - 400 + g), px(c + 400 + g))], fill=255)
upper = Image.new("L", (N, N), 0)
ImageDraw.Draw(upper).polygon([(0, 0), (N, 0), (0, N)], fill=255)  # above the anti-diagonal through the centre
upper = ImageChops.offset(upper, 0, 0)
top = ImageChops.multiply(plus, upper)
bottom = ImageChops.subtract(plus, upper)
shift = px(16)
bottom = ImageChops.offset(bottom, shift, -shift)  # slide along the cut
plus2 = ImageChops.subtract(ImageChops.lighter(top, bottom), cut)
white = ImageChops.subtract(disc, plus2)
img.paste((246, 246, 248, 255), (0, 0), white)
out = img.resize((1024, 1024), Image.LANCZOS)
dest = sys.argv[1]
for size in (32, 128, 256, 512, 1024):
    out.resize((size, size), Image.LANCZOS).save(f"{dest}/icon_{size}.png")
# Windows icon: embedded in editify.exe by build.rs (Explorer, taskbar and the
# installer's shortcuts read it from there) and used for the NSIS setup.exe.
# BMP entries rather than PNG so every Windows shell component can read them.
ico_sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
out.save(f"{dest}/editify.ico", sizes=[(s, s) for s in ico_sizes], bitmap_format="bmp")
