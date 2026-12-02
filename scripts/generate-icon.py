"""Render the code-native Unfold icon into a multi-resolution Windows ICO (Pillow)."""
from pathlib import Path
from PIL import Image, ImageDraw

root = Path(__file__).resolve().parent.parent
scale = 8
image = Image.new("RGBA", (64 * scale, 64 * scale))
draw = ImageDraw.Draw(image)
for points, color in [
    ([(16, 32), (32, 40), (32, 55), (16, 47)], "#a99af8"),
    ([(32, 40), (48, 32), (48, 47), (32, 55)], "#7960c9"),
    ([(8, 22), (24, 14), (32, 24), (16, 32)], "#e4dcff"),
    ([(32, 24), (40, 14), (56, 22), (48, 32)], "#c8b8ff"),
]:
    draw.polygon([(x * scale, y * scale) for x, y in points], fill=color)
image = image.resize((256, 256), Image.Resampling.LANCZOS)
image.save(root / "assets/unfold.png")
image.save(root / "assets/unfold.ico", sizes=[(n, n) for n in [16, 24, 32, 48, 64, 128, 256]])
