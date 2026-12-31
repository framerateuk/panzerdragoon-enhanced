# shots.py FILES...: the run's pictures, small, side by side in shots.png
import sys
from PIL import Image
im=[Image.open(f).convert('RGB') for f in sys.argv[1:]]
for i in im: i.thumbnail((960,600))
w=max(i.width for i in im); h=max(i.height for i in im); n=2
s=Image.new('RGB',(w*n,h*((len(im)+1)//n)),(90,0,90))
for k,i in enumerate(im): s.paste(i,(k%n*w,k//n*h))
s.save('shots.png')
