#!/usr/bin/env python3
"""Quita el fondo blanco a los iconos sin tocar el dibujo.

Lo de fuera del dibujo (blanco y sombra) pasa a transparente de forma que, puesto
sobre blanco, da el mismo color que el original. Lo de dentro no se cambia.
Uso: genera.py   ->   crates/apk/assets/iconos/*.png   (solo necesita Pillow)
"""
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
OUT = HERE.parents[1] / "crates/apk/assets/iconos"
SIZE, CLEAR = 192, 205


def clean(src):
    rgb = Image.open(src).convert("RGB")
    r, g, b = rgb.split()
    low = ImageChops.darker(ImageChops.darker(r, g), b)
    # Fuera es lo claro que se alcanza desde la esquina.
    zone = low.point(lambda v: 255 if v > CLEAR else 0)
    ImageDraw.floodfill(zone, (0, 0), 128)
    outside = zone.point(lambda v: 255 if v == 128 else 0).filter(ImageFilter.MaxFilter(7))
    px, worst = [], 0
    for (cr, cg, cb), out in zip(rgb.getdata(), outside.getdata()):
        if not out:
            px.append((cr, cg, cb, 255))
            continue
        a = 255 - min(cr, cg, cb)
        if a < 3:  # ruido de la compresión
            px.append((0, 0, 0, 0))
            worst = max(worst, a)
        else:
            px.append(tuple(round((c - 255 + a) * 255 / a) for c in (cr, cg, cb)) + (a,))
    img = Image.new("RGBA", rgb.size)
    img.putdata(px)
    x0, y0, x1, y1 = img.getchannel("A").point(lambda v: 255 if v > 127 else 0).getbbox()
    # Con margen: el inicio recorta en círculo los que llegan al borde.
    half = int(max(x1 - x0, y1 - y0) * 0.59)
    cx, cy = (x0 + x1) // 2, (y0 + y1) // 2
    img = img.crop((cx - half, cy - half, cx + half, cy + half))
    # Pillow reduce con el color multiplicado por la opacidad: sin bordes claros.
    img.resize((SIZE, SIZE), Image.LANCZOS).save(OUT / f"{src.stem}.png", optimize=True)
    return f"{src.stem}: dibujo de {2 * half} px, diferencia máxima sobre blanco {worst}/255"


if __name__ == "__main__":
    with ProcessPoolExecutor(3) as pool:
        for line in pool.map(clean, sorted((HERE / "originales").glob("*.webp"))):
            print(line)
