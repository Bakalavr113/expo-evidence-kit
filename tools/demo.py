"""Render the benchmark replay using Pillow, macOS fonts and FFmpeg on PATH."""
import json
import subprocess
from functools import lru_cache
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

root = Path(__file__).resolve().parents[1]
data = json.loads((root / 'research/vector-scale.json').read_text())
rows = data['results']
screens = [Image.open(root / f'docs/screenshots/{os}-rust.png') for os in ('ios', 'android')]
out = root / 'docs/demo'
out.mkdir(exist_ok=True)
fps = 24
mint, gold, white, dim = '#64edc0', '#ffbc73', '#f4fcfb', '#abc6ca'


@lru_cache(None)
def font(size, bold):
    name = 'Arial Bold' if bold else 'Arial'
    return ImageFont.truetype('/System/Library/Fonts/Supplemental/' + name + '.ttf', size)


def ease(t):
    x = min(1, max(0, t))
    return x*x*(3-2*x)


def frame(t):
    canvas = Image.new('RGB', (1280, 720), '#081c24')
    d = ImageDraw.Draw(canvas)

    def text(x, y, label, size=24, color=white, bold=False):
        d.text((x, y), label, font=font(size, bold), fill=color, anchor='lt')

    def bar(x, y, w, h, color):
        if w > 0:
            d.rounded_rectangle((x, y, x+w, y+h), radius=min(w/2, h/2), fill=color)

    for i, h in enumerate([12, 24, 18, 30]):
        bar(62+i*9, 68-h, 5, h, mint)
    text(112, 43, 'EXPO EVIDENCE KIT', 23, mint, True)
    mobile = t >= 15
    text(933, 43, 'NATIVE INTEGRATION' if mobile else 'APPLE SILICON  /  macOS', 21, dim, True)
    if mobile:
        text(60, 155, 'Rust inside Expo', 58, white, True)
        text(60, 249, 'React Native calls the Rust library', 30)
        text(60, 293, 'through Expo Modules and UniFFI.', 30)
        for i, line in enumerate(['Cosine similarity returned 0.8', 'Dimension mismatch caught']):
            y = 410+i*60
            bar(62, y, 7, 26, mint)
            text(89, y, line, 27, white, True)
        text(60, 590, 'Simulator checks only. Search timings above', 21, dim)
        text(60, 620, 'were measured on the Mac host.', 21, dim)
        for i, img in enumerate(screens):
            x = 660+i*291
            y = 110+int(30*(1-ease((t-15-i*.12)*2)))
            d.rounded_rectangle((x-5,y-5,x+img.width+5,y+565),14,fill='#28505c')
            canvas.paste(img, (x, y))
    else:
        n = min(3, int(t/3))
        row = rows[n]
        ratio = row['node']['p50_ms']/row['rust']['p50_ms']
        text(60, 115, f"{row['vectors']:,} vectors", 66, white, True)
        text(60, 205, 'Exact top 5    /    384 dimensions    /    100 timed queries', 27, dim)
        text(60, 291, 'MEDIAN SEARCH TIME    ·    LOWER IS BETTER', 20, dim, True)
        for j, (key, name, color) in enumerate([('rust','Rust',mint),('node','TypeScript / Node',gold)]):
            y = 357+j*92
            value = row[key]['p50_ms']
            progress = ease((t-3*n)/.8)
            text(60, y+5, name, 25, white, True)
            bar(312, y, 685, 36, '#193741')
            bar(312, y, 685*progress*value/row['node']['p50_ms'], 36, color)
            text(1024, y+2, f'{value:.2f} ms', 31, color, True)
        bar(60, 543, 1156, 2, '#28505c')
        text(60, 578, f'{ratio:.2f}×', 54, mint, True)
        text(235, 594, 'Node median / Rust median', 25, dim)
        text(694, 588, '400 / 400 rankings matched', 30, white, True)
        text(694, 632, 'Same five IDs in order, scores within 1e-10', 22, dim)
        for j in range(4):
            bar(945+j*70, 145, 54, 7, mint if j <= n else '#28505c')
    bar(0, 713, 1280*t/21, 7, mint)
    return canvas


video = out / 'comparison.mp4'
with subprocess.Popen(['ffmpeg','-loglevel','error','-y','-f','rawvideo','-pix_fmt','rgb24',
                       '-s','1280x720','-r',str(fps),'-i','-','-an','-vcodec','libx264',
                       '-pix_fmt','yuv420p','-crf','18','-movflags','+faststart',str(video)],
                      stdin=subprocess.PIPE) as encoder:
    for i in range(21*fps):
        encoder.stdin.write(frame(i/fps).tobytes())
    encoder.stdin.close()
    if encoder.wait():
        raise RuntimeError('Encoding failed')
subprocess.run(['ffmpeg','-loglevel','error','-y','-i',str(video),'-filter_complex',
                'fps=6,scale=800:-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=none',
                str(out/'comparison.gif')], check=True)
