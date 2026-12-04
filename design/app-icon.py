import math
import random
import sys

R = random.Random(7)
S = 1024
INSET = 100
SIDE = S - 2 * INSET
RAD = 186


def rot(p, a, c):
    x, y = p[0] - c[0], p[1] - c[1]
    ca, sa = math.cos(a), math.sin(a)
    return (c[0] + x * ca - y * sa, c[1] + x * sa + y * ca)


def rounded_rect(x, y, w, h, r, n=10):
    pts = []
    for cx, cy, a0 in [(x + w - r, y + r, -90), (x + w - r, y + h - r, 0), (x + r, y + h - r, 90), (x + r, y + r, 180)]:
        for i in range(n + 1):
            a = math.radians(a0 + 90 * i / n)
            pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    return pts


def scan(poly, angle, spacing, overshoot, jitter):
    c = (sum(p[0] for p in poly) / len(poly), sum(p[1] for p in poly) / len(poly))
    rp = [rot(p, -angle, c) for p in poly]
    ys = [p[1] for p in rp]
    y = min(ys) + spacing * 0.5
    segs = []
    while y < max(ys):
        xs = []
        for i in range(len(rp)):
            a, b = rp[i], rp[(i + 1) % len(rp)]
            if (a[1] <= y < b[1]) or (b[1] <= y < a[1]):
                t = (y - a[1]) / (b[1] - a[1])
                xs.append(a[0] + t * (b[0] - a[0]))
        xs.sort()
        for i in range(0, len(xs) - 1, 2):
            x0 = xs[i] - R.uniform(-overshoot * 0.4, overshoot)
            x1 = xs[i + 1] + R.uniform(-overshoot * 0.4, overshoot)
            yy = y + R.uniform(-jitter, jitter)
            segs.append(((x0, yy), (x1, yy + R.uniform(-jitter, jitter))))
        y += spacing * R.uniform(0.75, 1.25)
    return [(rot(a, angle, c), rot(b, angle, c)) for a, b in segs]


def zigzag(segs, color, width, opacity=1.0):
    if not segs:
        return ''
    pts = []
    for i, (a, b) in enumerate(segs):
        pts.extend([a, b] if i % 2 == 0 else [b, a])
    d = f'M{pts[0][0]:.1f},{pts[0][1]:.1f}'
    for i in range(1, len(pts)):
        p0, p1 = pts[i - 1], pts[i]
        mx, my = (p0[0] + p1[0]) / 2 + R.uniform(-16, 16), (p0[1] + p1[1]) / 2 + R.uniform(-16, 16)
        d += f' Q{mx:.1f},{my:.1f} {p1[0]:.1f},{p1[1]:.1f}'
    return f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round" opacity="{opacity}"/>'


def scribble_fill(poly, color, passes, width, spacing, overshoot=10, jitter=5):
    out = []
    for angle, op in passes:
        out.append(zigzag(scan(poly, math.radians(angle), spacing, overshoot, jitter), color, width, op))
    return ''.join(out)


def wobbly_outline(poly, color, width, loops=2, amp=5):
    out = []
    for _ in range(loops):
        pts = [(x + R.uniform(-amp, amp), y + R.uniform(-amp, amp)) for x, y in poly]
        d = f'M{pts[0][0]:.1f},{pts[0][1]:.1f}'
        for i in range(1, len(pts) + 1):
            p = pts[i % len(pts)]
            d += f' L{p[0]:.1f},{p[1]:.1f}'
        out.append(f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{width * R.uniform(0.8, 1.1):.1f}" stroke-linecap="round" stroke-linejoin="round"/>')
    return ''.join(out)


def scribble_line(p0, p1, color, width, wiggles=5, amp=7, back=True):
    pts = []
    for i in range(wiggles + 1):
        t = i / wiggles
        pts.append((p0[0] + (p1[0] - p0[0]) * t + R.uniform(-amp, amp) * 0.4, p0[1] + (p1[1] - p0[1]) * t + R.uniform(-amp, amp)))
    if back:
        for i in range(wiggles, -1, -1):
            t = i / wiggles
            pts.append((p0[0] + (p1[0] - p0[0]) * t + R.uniform(-amp, amp) * 0.4, p0[1] + (p1[1] - p0[1]) * t + R.uniform(-amp, amp) + 6))
    d = f'M{pts[0][0]:.1f},{pts[0][1]:.1f}'
    for i in range(1, len(pts)):
        d += f' L{pts[i][0]:.1f},{pts[i][1]:.1f}'
    return f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/>'


def blob(cx, cy, r, color):
    out = ''
    for k in range(3):
        pts = []
        for i in range(14):
            a = 2 * math.pi * i / 14
            rr = r * R.uniform(0.82, 1.08)
            pts.append((cx + rr * math.cos(a), cy + rr * math.sin(a)))
        d = f'M{pts[0][0]:.1f},{pts[0][1]:.1f}' + ''.join(f' L{x:.1f},{y:.1f}' for x, y in pts[1:]) + 'Z'
        out += f'<path d="{d}" fill="{color}" stroke="{color}" stroke-width="6" stroke-linejoin="round"/>'
    return out


def star(cx, cy, r_out, r_in, k=4, tilt=0):
    pts = []
    for i in range(2 * k):
        r = r_out if i % 2 == 0 else r_in
        a = math.radians(tilt - 90 + 180 * i / k)
        pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    return pts


bg = rounded_rect(INSET, INSET, SIDE, SIDE, RAD)

BLUE = '#2468db'
BLUE_LIGHT = '#4f90f3'
BLUE_PALE = '#86b5f9'
BLUE_DARK = '#1449b0'
NAVY = '#0c2766'
PAPER = '#ffffff'
LINE = '#9dbcf1'
TITLE = '#1b5fd1'


def poly_path(p, fill):
    return f'<path d="M{p[0][0]:.1f},{p[0][1]:.1f}' + ''.join(f' L{x:.1f},{y:.1f}' for x, y in p[1:]) + f'Z" fill="{fill}"/>'


def circle(cx, cy, r, n=36):
    return [(cx + r * math.cos(2 * math.pi * i / n), cy + r * math.sin(2 * math.pi * i / n)) for i in range(n)]


parts = [poly_path(bg, BLUE)]
parts.append(scribble_fill(bg, BLUE_LIGHT, [(-34, 0.9)], 54, 62, 70, 22))
parts.append(scribble_fill(bg, BLUE_PALE, [(-20, 0.45)], 26, 96, 70, 30))
parts.append(scribble_fill(bg, BLUE_DARK, [(-58, 0.4)], 24, 110, 80, 34))
for (x0, y0, x1, y1) in [(96, 250, 270, 100), (130, 300, 230, 160), (740, 930, 930, 760), (100, 840, 270, 930), (860, 110, 930, 300)]:
    parts.append(scribble_line((x0, y0), (x1, y1), NAVY, 22, 4, 16))

cx, cy = 478, 520
tilt = math.radians(-4)
w, h, fold = 410, 540, 118
P = lambda x, y: rot((cx + x, cy + y), tilt, (cx, cy))
paper = [P(x, y) for x, y in [(-w / 2, -h / 2), (w / 2 - fold, -h / 2), (w / 2, -h / 2 + fold), (w / 2, h / 2), (-w / 2, h / 2)]]
shadow = [(x + 22, y + 28) for x, y in paper]
parts.append(scribble_fill(shadow, NAVY, [(12, 0.55)], 30, 22, 4, 3))
parts.append(scribble_fill(paper, PAPER, [(-24, 1), (62, 1)], 40, 40, 22, 10))
parts.append(scribble_fill(paper, '#eef4ff', [(-50, 0.9)], 22, 40, 16, 8))
fold_tri = [P(x, y) for x, y in [(w / 2 - fold, -h / 2), (w / 2 - fold, -h / 2 + fold), (w / 2, -h / 2 + fold)]]
parts.append(scribble_fill(fold_tri, '#bcd3fa', [(40, 1)], 22, 16, 6, 3))
parts.append(wobbly_outline(fold_tri, NAVY, 12, 1, 3))
parts.append(wobbly_outline(paper, NAVY, 15, 2, 6))

x0 = -w / 2 + 58
parts.append(scribble_line(P(x0, -95), P(x0 + 210, -95), TITLE, 30, 6, 5))
for i, ln in enumerate([280, 280, 220, 140]):
    y = -15 + i * 62
    parts.append(scribble_line(P(x0, y), P(x0 + ln, y), LINE, 18, 6, 5))

bx, by = 700, 738
parts.append(scribble_fill(circle(bx, by, 132), PAPER, [(-30, 1), (40, 1)], 34, 26, 10, 6))
parts.append(scribble_fill(circle(bx, by, 106), NAVY, [(-35, 1), (50, 1)], 30, 22, 8, 5))
parts.append(scribble_fill(circle(bx, by, 106), '#1d3f8f', [(10, 0.6)], 16, 34, 6, 5))
parts.append(wobbly_outline(circle(bx, by, 134, 24), NAVY, 12, 2, 4))
big = star(bx, by, 88, 17, 4, 0)
parts.append(poly_path(big, '#ffffff'))
parts.append(wobbly_outline(big, '#ffffff', 6, 1, 2))
small = star(bx + 64, by - 66, 26, 8, 4, 0)
parts.append(poly_path(small, '#a9c8ff'))

clip = f'<clipPath id="c"><path d="M{bg[0][0]},{bg[0][1]}' + ''.join(f' L{x:.1f},{y:.1f}' for x, y in bg[1:]) + 'Z"/></clipPath>'
svg = f'''<svg xmlns="http://www.w3.org/2000/svg" width="{S}" height="{S}" viewBox="0 0 {S} {S}">
<defs>{clip}
<filter id="wob" x="-5%" y="-5%" width="110%" height="110%"><feTurbulence type="fractalNoise" baseFrequency="0.014" numOctaves="2" seed="3"/><feDisplacementMap in="SourceGraphic" scale="16"/></filter>
<filter id="sh" x="-10%" y="-10%" width="120%" height="120%"><feDropShadow dx="0" dy="10" stdDeviation="14" flood-color="#000" flood-opacity=".28"/></filter>
</defs>
<g filter="url(#sh)"><g clip-path="url(#c)"><g filter="url(#wob)">{''.join(parts)}</g></g></g>
</svg>'''
open(sys.argv[1], 'w').write(svg)
