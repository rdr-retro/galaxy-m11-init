#!/usr/bin/env python3
"""Dibuja la bootanimation SVG (SMIL) como los PNG que embebe el init.

Uso: python3 -I render-bootanim.py ANIMACION.svg CARPETA_SALIDA [resvg]
139 fotogramas de 648x648 (el 90 % de los 720 del panel, sin escalar) a 20 fps (86 de intro y 53 del ciclo del aura).
Necesita resvg (cargo install resvg) y Pillow."""
import concurrent.futures, copy, os, subprocess, sys, tempfile
import xml.etree.ElementTree as ET
from PIL import Image

NS = "{http://www.w3.org/2000/svg}"
src, out = sys.argv[1:3]
resvg = sys.argv[3] if len(sys.argv) > 3 else "resvg"
root = ET.parse(src).getroot()
os.makedirs(out, exist_ok=True)

def nums(s): return [float(x) for x in s.replace(",", " ").split()]
def bezier(spline, x):
    x1, y1, x2, y2 = nums(spline)
    f = lambda a, b, t: 3*a*t*(1-t)**2 + 3*b*t*t*(1-t) + t**3
    lo, hi = 0.0, 1.0
    for _ in range(40):
        t = (lo + hi) / 2
        lo, hi = (t, hi) if f(x1, x2, t) < x else (lo, t)
    return f(y1, y2, t)

def value(a, t):
    """Valor de la animación en t, o None si aún no actúa."""
    begin, tag = float(a.get("begin").rstrip("s")), a.tag[len(NS):]
    if t < begin - 1e-9: return None
    if tag == "set": return a.get("to")
    u = (t - begin) / float(a.get("dur").rstrip("s"))
    if u >= 1: u = u % 1 if a.get("repeatCount") == "indefinite" else 1.0
    vals = [nums(v) for v in (a.get("values") or a.get("from") + ";" + a.get("to")).split(";")]
    keys = [float(k) for k in a.get("keyTimes").split(";")]
    i = max(n for n in range(len(keys) - 1) if keys[n] <= u)
    k = bezier(a.get("keySplines").split(";")[i], (u - keys[i]) / (keys[i+1] - keys[i]))
    v = " ".join(f"{p + (q - p) * k:.5f}" for p, q in zip(vals[i], vals[i+1]))
    return f"{a.get('type')}({v})" if tag == "animateTransform" else v

def frame(n):
    r = copy.deepcopy(root)
    for el in list(r.iter()):
        for a in [c for c in el if c.tag in (NS + "animate", NS + "animateTransform", NS + "set")]:
            v = value(a, n * 0.05)
            if v is not None: el.set(a.get("attributeName"), v)
            el.remove(a)
    r.set("width", "648"); r.set("height", "648"); r.set("viewBox", "0 420 1080 1080")
    with tempfile.TemporaryDirectory() as d:
        ET.ElementTree(r).write(d + "/f.svg")
        subprocess.run([resvg, d + "/f.svg", d + "/f.png"], check=True)
        im = Image.new("RGB", (648, 648))
        im.paste(p := Image.open(d + "/f.png").convert("RGBA"), mask=p)
        im.save(f"{out}/{n+1:04}.png", optimize=True)

with concurrent.futures.ThreadPoolExecutor(3) as ex:
    list(ex.map(frame, range(139)))
print("139 fotogramas,", sum(os.path.getsize(f"{out}/{n+1:04}.png") for n in range(139)), "bytes")
