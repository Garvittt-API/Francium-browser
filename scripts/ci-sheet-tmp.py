import base64, io, os, sys
from PIL import Image, ImageDraw
names = sys.argv[1].split(",")
found = [n for n in names if os.path.exists(f"shots/{n}.png")]
sheet = Image.new("RGB", (1200, 400 * ((len(found) + 1) // 2)), (255, 0, 255))
for i, name in enumerate(found):
    image = Image.open(f"shots/{name}.png").convert("RGB")
    image.thumbnail((596, 396), Image.LANCZOS)
    at = (i % 2 * 600 + 2, i // 2 * 400 + 2)
    sheet.paste(image, at)
    ImageDraw.Draw(sheet).text((at[0] + 250, at[1] + 380), name, fill=(255, 90, 54))
for quality in (75, 55, 40, 28, 18):
    out = io.BytesIO()
    sheet.save(out, "WEBP", quality=quality, method=6)
    data = base64.b64encode(out.getvalue()).decode()
    if len(data) <= 17 * 3900:
        break
for i in range((len(data) + 3899) // 3900):
    print(f"::{('notice', 'warning', 'error')[i // 10]} title={sys.argv[2]}-{i:02d}::{data[i*3900:(i+1)*3900]}")
