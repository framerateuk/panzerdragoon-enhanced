"""Draws the program's icon (own artwork, nothing of the game): launcher/icon.png and icon.ico. Needs Pillow."""
import os
from PIL import Image, ImageDraw
os.chdir(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
S = 4
im = Image.new("RGBA", (256 * S, 256 * S), (0, 0, 0, 0))
d = ImageDraw.Draw(im)
b = lambda *v: [x * S for x in v]
# dusk over the sea
d.rounded_rectangle(b(8, 8, 248, 248), 36 * S, fill=(38, 50, 104))
low = Image.new("RGBA", im.size, (0, 0, 0, 0))
ImageDraw.Draw(low).rounded_rectangle(b(8, 8, 248, 248), 36 * S, fill=(22, 92, 122))
im.paste(low.crop(b(0, 180, 256, 256)), b(0, 180)[:2], low.crop(b(0, 180, 256, 256)))
d.ellipse(b(150, 34, 212, 96), fill=(238, 206, 140))
for y, x0, x1 in ((196, 120, 206), (210, 60, 130), (222, 140, 190)):
    d.line(b(x0, y, x1, y), fill=(96, 170, 190), width=4 * S)
# a winged beast in flight, from the side
W, G, K = (236, 240, 246), (160, 176, 206), (70, 96, 176)
d.polygon(b(116, 126, 92, 40, 46, 24, 70, 62, 62, 82, 84, 100, 88, 128), fill=K)
d.polygon(b(132, 130, 134, 52, 96, 20, 104, 66, 92, 84, 104, 110, 100, 132), fill=W)
d.polygon(b(24, 172, 70, 142, 110, 122, 160, 122, 186, 108, 196, 92, 232, 104, 208, 114, 196, 134, 166, 148, 118, 154, 74, 154), fill=W)
d.polygon(b(24, 172, 74, 154, 118, 154, 166, 148, 196, 134, 176, 136, 118, 144, 72, 146), fill=G)
d.polygon(b(196, 92, 176, 82, 188, 104), fill=G)
d.ellipse(b(204, 98, 211, 105), fill=(30, 36, 60))
im = im.resize((256, 256), Image.LANCZOS)
im.save("launcher/icon.png")
im.save("launcher/icon.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
