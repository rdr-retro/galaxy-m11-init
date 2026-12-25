#!/usr/bin/env python3
"""Escribe las claves y constantes públicas de camera2 a partir del SDK
(`javap` sobre android.jar) y de los números de la cabecera del NDK."""
import re, subprocess, sys
jar, ndk, out = sys.argv[1:]
P = 'android.hardware.camera2.'
def javap(c): return subprocess.run(['javap', '-constants', '-cp', jar, P + c], capture_output=True, text=True, check=True).stdout
TIPOS = {'byte': 0, 'int32': 1, 'float': 2, 'int64': 3, 'double': 4, 'rational': 5}
secciones, tags, base, n = {}, {}, None, 0
for l in open(ndk):
    if m := re.match(r'\s+ACAMERA_(\w+)\s*(=\s*0x([0-9a-fA-F]+))?,?\s*$', l):
        if base is None: base = 0
        if m[3]: base = int(m[3], 16)
        secciones.setdefault(m[1], base); base += 1
    if m := re.match(r'\s+ACAMERA_(\w+) =\s*// (\w+)', l): nombre, tipo = m[1], TIPOS.get(m[2])
    if (m := re.match(r'\s+ACAMERA_(\w+)_START( \+ (\d+))?,', l)) and nombre:
        tags[nombre] = (secciones[m[1]] << 16 | int(m[3] or 0), tipo); nombre = None
assert tags['CONTROL_AE_MODE'] == (0x10003, 0) and tags['SENSOR_TIMESTAMP'][0] == 0xe0010, tags.get('CONTROL_AE_MODE')
tags['SCALER_STREAM_CONFIGURATION_MAP'] = (0xd000a, 1)
for i, q in enumerate(['AE', 'AWB', 'AF']): tags['CONTROL_MAX_REGIONS_' + q] = (tags['CONTROL_MAX_REGIONS'][0], 1)
CLASE = {'Integer': 'I', 'Boolean': 'Z', 'Byte': 'B', 'Long': 'J', 'Float': 'F', 'String': 'T', 'int[]': 'i', 'boolean[]': 'z', 'float[]': 'f', 'long[]': 'j',
    'Size': 'S', 'Size[]': 's', 'SizeF': 'P', 'Range<Integer>': 'R', 'Range<Integer>[]': 'r', 'Range<Long>': 'L', 'Range<Float>': 'G', 'Rational': 'Q',
    'Rect': 'X', 'Rect[]': 'x', 'MeteringRectangle[]': 'M', 'StreamConfigurationMap': 'C', 'Face[]': 'V', 'Location': 'O'}
SEC = sorted(secciones, key=len, reverse=True)
def nombre_de(k):
    s = next((s for s in SEC if k.startswith(s + '_')), k.split('_')[0]); r = k[len(s) + 1:].lower().split('_')
    c = {'COLOR_CORRECTION': 'colorCorrection', 'NOISE_REDUCTION': 'noiseReduction', 'HOT_PIXEL': 'hotPixel', 'BLACK_LEVEL': 'blackLevel', 'LOGICAL_MULTI_CAMERA': 'logicalMultiCamera', 'DISTORTION_CORRECTION': 'distortionCorrection'}.get(s)
    return 'android.' + (c or s.lower().replace('_', '.')) + '.' + r[0] + ''.join(x.capitalize() for x in r[1:])
for c in ['CameraCharacteristics', 'CaptureRequest', 'CaptureResult']:
    s = open(f'plantillas/{c}.java').read(); b = []
    for t, k in re.findall(r'Key<(.*)> ([A-Z_0-9]+);', javap(c)):
        corto = re.sub(r'[a-z0-9.]+\.(?=[A-Z])', '', t); tag, tipo = tags.get(k, (0, 0))
        kind = CLASE.get(corto, '-')
        if k.startswith('CONTROL_MAX_REGIONS_'): kind = {'AE': '0', 'AWB': '1', 'AF': '2'}[k[20:]]
        if k == 'STATISTICS_FACES': tag = 1
        if kind == 'O': tag = 0x70000
        t = re.sub(r'\bjava\.lang\.', '', t)
        b.append(f'    public static final Key<{t}> {k} = new Key<>("{nombre_de(k)}", {tag:#x}, \'{kind}\', {tipo or 0});')
    open(f'{out}/{c}.java', 'w').write(s.replace('    // CLAVES', '\n'.join(b)))
c = re.findall(r'public static final int (\w+) = (-?\d+);', javap('CameraMetadata'))
open(f'{out}/CameraMetadata.java', 'w').write('package android.hardware.camera2;\n\n/** Generado por genera.py. */\npublic abstract class CameraMetadata<TKey> {\n'
    + ''.join(f'    public static final int {n} = {v};\n' for n, v in c) + '\n    CameraMetadata() {}\n    public abstract java.util.List<TKey> getKeys();\n}\n')
