"""Détoure le logo (fond blanc -> transparent), ajoute un contour blanc et le cadre en carré 1024."""
import sys
from PIL import Image, ImageDraw, ImageFilter, ImageChops

src, out = sys.argv[1], sys.argv[2]
rgb = Image.open(src).convert("RGB")
w, h = rgb.size

# Fond = blanc relié aux bords de l'image.
marker = (255, 0, 255)
filled = rgb.copy()
for xy in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)]:
    ImageDraw.floodfill(filled, xy, marker, thresh=40)
bg = Image.eval(ImageChops.difference(filled, Image.new("RGB", (w, h), marker)).convert("L"), lambda v: 255 if v < 8 else 0)
alpha = ImageChops.invert(bg)

# Contour blanc façon autocollant, redessiné proprement autour de la forme.
outline = alpha.filter(ImageFilter.MaxFilter(17)).filter(ImageFilter.GaussianBlur(1.2))
logo = rgb.convert("RGBA")
logo.putalpha(alpha.filter(ImageFilter.GaussianBlur(0.6)))
base = Image.new("RGBA", (w, h), (255, 255, 255, 0))
base.putalpha(outline)
base = Image.composite(Image.new("RGBA", (w, h), (255, 255, 255, 255)), base, outline)
base.alpha_composite(logo)

# Carré centré avec une petite marge.
box = outline.getbbox()
crop = base.crop(box)
side = int(max(crop.size) * 1.04)
square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
square.paste(crop, ((side - crop.width) // 2, (side - crop.height) // 2))
square.resize((1024, 1024), Image.LANCZOS).save(out)
print("ok", box, side)
