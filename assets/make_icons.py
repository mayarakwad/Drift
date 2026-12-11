"""Builds the Drift app icon from drift-logo-full.png (the ball only, transparent background).
Outputs: drift-ball.png (512), drift-icon-256.png, drift.ico (16..256).
Run:  python make_icons.py   (needs pillow, numpy, scipy; nothing here runs at build time)"""
import numpy as np
from PIL import Image, ImageFilter
from scipy import ndimage

src = Image.open("drift-logo-full.png").convert("RGB")
a = np.asarray(src).astype(np.float32)
H, W, _ = a.shape
mx = a.max(axis=2)

# Core mask of the ball: bright enough, below the wordmark, holes filled.
m = (mx > 60)
m[:380, :] = False
mask = Image.fromarray((m * 255).astype(np.uint8))
# keep only the largest blob by flood-filling from the ball centre region
ys, xs = np.nonzero(m)
x0, x1, y0, y1 = xs.min(), xs.max(), ys.min(), ys.max()
cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
# keep the biggest blob, fill its holes (the eyes)
lab, n = ndimage.label(m)
sizes_ = ndimage.sum(m, lab, range(1, n + 1))
m = lab == (1 + int(np.argmax(sizes_)))
filled = ndimage.binary_fill_holes(m)
ys, xs = np.nonzero(filled)
x0, x1, y0, y1 = xs.min(), xs.max(), ys.min(), ys.max()
cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
# Fit an ellipse to the clear part of the silhouette (the bottom melts into the floor shadow, so a
# clean shape is better than the thresholded mask there).
pts = []
for y in range(int(y0) + 8, 790, 6):
    r = np.nonzero(filled[y])[0]
    pts += [(r.min(), y), (r.max(), y)]
for x in range(int(x0) + 120, int(x1) - 120, 6):
    c = np.nonzero(filled[:, x])[0]
    pts.append((x, c.min()))
P = np.array(pts, dtype=np.float64)
M = np.column_stack([P[:, 0] ** 2, P[:, 1] ** 2, P[:, 0], P[:, 1]])
A_, B_, C_, D_ = np.linalg.lstsq(M, np.ones(len(P)), rcond=None)[0]
ecx, ecy = -C_ / (2 * A_), -D_ / (2 * B_)
k = 1 + A_ * ecx ** 2 + B_ * ecy ** 2
ea, eb = np.sqrt(k / A_), np.sqrt(k / B_)
yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
# Top half: the fitted ellipse. Bottom half: a flatter super-ellipse that ends where the fur meets
# the floor shadow (y ~ 903), so the underside is round and clean.
P_LOW, B_LOW = 2.5, 210.0
dxn = np.abs(xx - ecx) / ea
r_top = np.sqrt(dxn ** 2 + ((yy - ecy) / eb) ** 2)
r_low = (dxn ** P_LOW + (np.abs(yy - ecy) / B_LOW) ** P_LOW) ** (1 / P_LOW)
rr = np.where(yy <= ecy, r_top, r_low)   # 1.0 on the outline
print("ellipse", round(ecx), round(ecy), round(ea), round(eb), "bottom", round(ecy + B_LOW))
core = np.clip((0.985 - rr) / 0.03, 0, 1).astype(np.float32)      # solid inside, ~4px soft rim
x0, x1, y0, y1 = ecx - ea, ecx + ea, ecy - eb, ecy + B_LOW
cx, cy = ecx, ecy

# Outside the core: fur edge. Treat the pixel as colour-over-black, so alpha comes from brightness
# relative to the ball's fur colour and the colour is un-premultiplied (no dark halo).
ref = np.percentile(mx[(core > 0.99) & (yy < ecy)], 60)
edge_alpha = np.clip(mx / ref, 0, 1)
# fade the far-out glow/shadow to nothing
edge_alpha = np.clip((edge_alpha - 0.10) / 0.90, 0, 1)
alpha = np.maximum(core, edge_alpha)
edge_alpha_mask = np.where(yy <= ecy + 40, rr < 1.06, rr < 1.015)
alpha = np.where(edge_alpha_mask, alpha, 0)
# limit to a box around the ball so stray glow never leaks in
box = np.zeros_like(alpha); pad = 40
box[max(0, int(y0) - pad):int(y1) + pad, max(0, int(x0) - pad):int(x1) + pad] = 1
alpha *= box
safe = np.maximum(alpha, 1e-3)[..., None]
rgb = np.where(alpha[..., None] >= 0.999, a, np.clip(a / safe, 0, 255))
out = np.dstack([rgb, alpha[..., None] * 255]).astype(np.uint8)
img = Image.fromarray(out, "RGBA")

# Crop square around the ball, with a little padding.
side = int(max(x1 - x0, y1 - y0) * 1.10)
l = int(cx - side / 2); t = int(cy - side / 2)
sq = img.crop((l, t, l + side, t + side))
big = sq.resize((512, 512), Image.LANCZOS)
big.save("drift-ball.png")
big.resize((256, 256), Image.LANCZOS).save("drift-icon-256.png")
sizes = [16, 24, 32, 48, 64, 128, 256]
big.save("drift.ico", sizes=[(s, s) for s in sizes])
print("ball box", x0, y0, x1, y1, "ref", ref, "side", side)
