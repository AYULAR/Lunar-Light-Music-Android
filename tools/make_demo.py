"""Makes the demo songs and covers for the prototype. Everything here is synthesized, so nothing needs a licence.
Usage: make_demo.py <index 0-4> <out dir>"""
import sys, subprocess, numpy as np
from PIL import Image, ImageDraw, ImageFilter
SR = 48000
SONGS = [  # name, bpm, root midi, chords, bars, seed, cover size
    ("moonlit", 92, 57, [(0,3,7,10),(-4,0,3,7),(-7,-4,0,3),(-2,2,5,9)], 36, 1, (1200,1200)),
    ("harbor", 124, 53, [(0,4,7,11),(-3,0,4,7),(-5,-1,2,5),(-7,-3,0,4)], 44, 2, (1280,720)),
    ("paper", 78, 60, [(0,4,7,9),(5,9,12,16),(-3,0,4,7),(-5,-1,2,7)], 28, 3, (1200,1200)),
    ("neon", 138, 50, [(0,3,7,14),(-2,2,5,12),(-4,0,3,10),(-5,-2,2,9)], 48, 4, (1280,720)),
    ("snow", 100, 62, [(0,4,7,14),(-3,0,4,9),(5,9,12,14),(-5,-1,2,7)], 34, 5, (1200,1200)),
]
hz = lambda m: 440.0 * 2 ** ((m - 69) / 12)
def song(i, out):
    name, bpm, root, chords, bars, seed, _ = SONGS[i]
    rng = np.random.default_rng(seed); beat = 60 / bpm; n = int(bars * 4 * beat * SR) + SR * 2
    mix = np.zeros((n, 2), np.float32)
    def add(t, sig, gain, pan=0.0):
        a = int(t * SR); b = min(n, a + len(sig))
        if a >= n: return
        mix[a:b, 0] += sig[:b-a] * gain * (1 - max(0, pan)); mix[a:b, 1] += sig[:b-a] * gain * (1 + min(0, pan))
    T = lambda d: np.arange(int(d * SR)) / SR
    t = T(.35); kick = np.sin(2*np.pi*(45*t + 90*(1-np.exp(-t*28))/28)) * np.exp(-t*9)
    t = T(.22); snare = (rng.standard_normal(len(t))*.6 + np.sin(2*np.pi*190*t)*.5) * np.exp(-t*20)
    t = T(.06); hat = np.diff(rng.standard_normal(len(t)+1)) * np.exp(-t*70)
    def tone(m, d, harm, atk, dec):
        t = T(d); s = sum(a*np.sin(2*np.pi*hz(m)*k*t) for k, a in harm if hz(m)*k < 18000)
        return s * np.minimum(1, t/atk) * np.exp(-t*dec) * np.minimum(1, (d-t)/.03)
    scale = [0,2,3,7,10,12,14,15] if i in (0,3) else [0,2,4,7,9,12,14,16]
    for b in range(bars):
        ch = chords[b % 4]; t0 = b*4*beat; full = 4 <= b < bars-2; mid = not (bars//2 <= b < bars//2+4)
        for j, c in enumerate(ch):
            add(t0, tone(root+c, 4*beat, [(1,1),(2,.4),(3,.22),(5,.08)], .25, .35), .075, (j-1.5)*.35)
        for q in range(8):
            if full: add(t0+q*beat/2, tone(root-24+ch[0], beat/2, [(1,1),(2,.5),(3,.2)], .006, 3), .26)
            if b >= 2: add(t0+q*beat/2+beat/4*(q%2)*.1, hat, .10 if q%2 else .06, .3)
        for q in range(4):
            if full and mid: add(t0+q*beat, kick, .55)
            if full and mid and q%2: add(t0+q*beat, snare, .24)
        step = 0.0
        while step < 4 and b >= 1:
            d = rng.choice([.5,.5,1,1.5]); m = root+12+rng.choice(scale)
            if rng.random() < .8: add(t0+step*beat, tone(m, d*beat+.35, [(1,1),(2,.3),(4,.15),(7,.05)], .008, 3.2), .13, rng.uniform(-.5,.5))
            step += d
    mix *= np.minimum(1, np.arange(n, 0, -1) / (SR*2))[:, None]
    mix = np.tanh(mix*1.15)*.86
    p = subprocess.run(["ffmpeg","-v","error","-y","-f","f32le","-ar",str(SR),"-ac","2","-i","-","-c:a","aac","-b:a","160k",f"{out}/{name}.m4a"], input=mix.astype("<f4").tobytes())
    assert p.returncode == 0
def cover(i, out):
    name, *_, seed, (w, h) = SONGS[i]; rng = np.random.default_rng(seed+50)
    y, x = np.mgrid[0:h, 0:w].astype(np.float32); u, v = x/w, y/h
    pal = [((24,28,72),(196,120,176),(250,214,170)), ((8,62,92),(40,150,170),(250,170,110)), ((238,214,186),(214,128,104),(108,70,96)), ((26,8,48),(210,30,120),(40,210,230)), ((168,196,226),(232,238,248),(92,120,170))][i]
    a, b, c = [np.array(p, np.float32) for p in pal]
    k = (v + .12*np.sin(u*5+seed) + .06*np.sin(u*13+v*4))[..., None]
    img = np.where(k < .55, a + (b-a)*np.clip(k/.55, 0, 1), b + (c-b)*np.clip((k-.55)/.45, 0, 1))
    im = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8)).convert("RGBA"); lay = Image.new("RGBA", im.size); d = ImageDraw.Draw(lay)
    r = h*.17; cx, cy = w*(.32+.09*i), h*.33
    d.ellipse((cx-r, cy-r, cx+r, cy+r), fill=tuple(int(q) for q in c)+(235,))
    for l in range(5):
        base = h*(.62+.085*l); xs = np.linspace(0, w, 80); ys = base + h*.05*np.sin(xs/w*(5+l*1.7)+seed*l) + h*.02*np.sin(xs/w*17+l)
        f = l/4; col = tuple(int(q) for q in (a*(1-f*.75)))+(int(120+100*f),)
        d.polygon([(0,h)]+list(zip(xs, ys))+[(w,h)], fill=col)
    for _ in range(70):
        sx, sy, s = rng.uniform(0,w), rng.uniform(0,h*.55), rng.uniform(1,3.2); d.ellipse((sx-s,sy-s,sx+s,sy+s), fill=(255,255,255,int(rng.uniform(60,200))))
    Image.alpha_composite(im, lay).convert("RGB").filter(ImageFilter.GaussianBlur(.6)).save(f"{out}/{name}.jpg", quality=90)
i = int(sys.argv[1]); cover(i, sys.argv[2]); song(i, sys.argv[2])
