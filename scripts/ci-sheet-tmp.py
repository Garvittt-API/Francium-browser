import base64, io, os, sys
from PIL import Image, ImageDraw
names = sys.argv[1].split(",")
cell, columns = (600, 400), 2
found = [n for n in names if os.path.exists(f"shots/{n}.png")]
sheet = Image.new("RGB", (cell[0] * columns, cell[1] * ((len(found) + 1) // columns)), (255, 0, 255))
for i, name in enumerate(found):
    image = Image.open(f"shots/{name}.png").convert("RGB")
    image.thumbnail((cell[0] - 4, cell[1] - 4), Image.LANCZOS)
    at = (i % columns * cell[0] + 2, i // columns * cell[1] + 2)
    sheet.paste(image, at)
    ImageDraw.Draw(sheet).text((at[0] + 300, at[1] + 384), name, fill=(255, 90, 54))
for quality in (70, 55, 40, 28, 18, 10):
    out = io.BytesIO()
    sheet.save(out, "WEBP", quality=quality, method=6)
    data = base64.b64encode(out.getvalue()).decode()
    if len(data) <= int(sys.argv[3]) * 3900:
        break
for i in range((len(data) + 3899) // 3900):
    level = ("notice", "warning", "error")[i // 10]
    print(f"::{level} title={sys.argv[2]}-{i:02d}::{data[i*3900:(i+1)*3900]}")
