# Draws the text file written by `MEGAFM_DUMP=out.txt cargo test dump_layout -- --ignored` as a PNG.
# Usage: python3 tools/render_layout.py out.txt out.png   (needs Pillow; fonts are approximate)
import sys
from PIL import Image, ImageDraw, ImageFont
src, dst = sys.argv[1], sys.argv[2]
K = 1.5
fonts = {}
def font(size, mono=False):
    key = (round(size*K), mono)
    if key not in fonts:
        for name in (["DejaVuSansMono.ttf","UbuntuMono-R.ttf"] if mono else ["Ubuntu-R.ttf","DejaVuSans.ttf"]):
            try:
                fonts[key] = ImageFont.truetype(name, key[0]); break
            except OSError: pass
        else: fonts[key] = ImageFont.load_default()
    return fonts[key]
def col(s):
    r,g,b,a = map(int, s.split(',')); return (r,g,b,a)
lines = open(src).read().splitlines()
w,h = map(float, lines[0].split()[1:3])
im = Image.new("RGBA", (int(w*K), int(h*K)), (0x16,0x18,0x1c,255))
d = ImageDraw.Draw(im, "RGBA")
for ln in lines[1:]:
    t = ln.split(' ')
    k = t[0]
    if k == 'R':
        x,y,rw,rh = map(float, t[1:5]); fill = col(t[5]); sw = float(t[6]); sc = col(t[7])
        box = [x*K, y*K, (x+rw)*K, (y+rh)*K]
        if box[2] < box[0] or box[3] < box[1]: continue
        if fill[3] > 0: d.rectangle(box, fill=fill)
        if sw > 0 and sc[3] > 0: d.rectangle(box, outline=sc, width=max(1, round(sw*K)))
    elif k == 'L':
        x1,y1,x2,y2,sw = map(float, t[1:6]); d.line([x1*K,y1*K,x2*K,y2*K], fill=col(t[6]), width=max(1, round(sw*K)))
    elif k == 'C':
        x,y,r = map(float, t[1:4]); d.ellipse([(x-r)*K,(y-r)*K,(x+r)*K,(y+r)*K], fill=col(t[4]))
    elif k == 'P':
        pts = list(map(float, t[2:])); pts = [(pts[i]*K, pts[i+1]*K) for i in range(0, len(pts)-1, 2)]
        if len(pts) >= 3 and col(t[1])[3] > 0: d.polygon(pts, fill=col(t[1]))
    elif k == 'T':
        x,y,size = map(float, t[1:4]); d.text((x*K, y*K), ' '.join(t[5:]), fill=col(t[4]), font=font(size*0.92))
im.convert("RGB").save(dst)
