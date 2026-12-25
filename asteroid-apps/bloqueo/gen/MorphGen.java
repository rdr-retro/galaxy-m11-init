/*
 * Copyright 2024 The Android Open Source Project
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 * Modificado para ASTEROID (2026): las siete figuras del indicador de espera de
 * Material 3 (MaterialShapes.kt, LoadingIndicator.kt), pasadas a Java. Se
 * ejecuta en el PC con androidx.graphics:graphics-shapes y escribe Morphs.java:
 * el móvil solo mezcla puntos ya emparejados.
 */
import androidx.graphics.shapes.*;
import java.util.*;

public class MorphGen {
    static final class P {
        final double x, y; final CornerRounding r;
        P(double x, double y, double... r) {
            this.x = x; this.y = y;
            this.r = new CornerRounding(r.length > 0 ? (float) r[0] : 0, r.length > 1 ? (float) r[1] : 0);
        }
        P(double x, double y, CornerRounding r) { this.x = x; this.y = y; this.r = r; }
    }

    static RoundedPolygon custom(int reps, boolean mirroring, P... points) {
        final double c = 0.5;
        final List<P> out = new ArrayList<>();
        final int n = points.length;
        if (mirroring) {
            final double section = 2 * Math.PI / (reps * 2);
            final double first = Math.atan2(points[0].y - c, points[0].x - c);
            for (int it = 0; it < reps * 2; it++) {
                for (int index = 0; index < n; index++) {
                    final int i = it % 2 == 0 ? index : n - 1 - index;
                    if (i == 0 && it % 2 != 0) continue;
                    final double angle = Math.atan2(points[i].y - c, points[i].x - c);
                    final double a = section * it + (it % 2 == 0 ? angle : section - angle + 2 * first);
                    final double d = Math.hypot(points[i].x - c, points[i].y - c);
                    out.add(new P(Math.cos(a) * d + c, Math.sin(a) * d + c, points[i].r));
                }
            }
        } else {
            for (int it = 0; it < n * reps; it++) {
                final P p = points[it % n];
                final double a = (it / n) * 2 * Math.PI / reps, x = p.x - c, y = p.y - c;
                out.add(new P(x * Math.cos(a) - y * Math.sin(a) + c, x * Math.sin(a) + y * Math.cos(a) + c, p.r));
            }
        }
        final float[] v = new float[out.size() * 2];
        final List<CornerRounding> r = new ArrayList<>();
        for (int i = 0; i < out.size(); i++) {
            v[2 * i] = (float) out.get(i).x; v[2 * i + 1] = (float) out.get(i).y;
            r.add(out.get(i).r);
        }
        return RoundedPolygonKt.RoundedPolygon(v, CornerRounding.Unrounded, r, 0.5f, 0.5f);
    }

    /** Escala y luego gira. El resultado va empaquetado como FloatFloatPair. */
    static RoundedPolygon transform(RoundedPolygon p, double sx, double sy, double degrees) {
        final double a = Math.toRadians(degrees), cos = Math.cos(a), sin = Math.sin(a);
        final PointTransformer t = (PointTransformer) java.lang.reflect.Proxy.newProxyInstance(
                MorphGen.class.getClassLoader(), new Class<?>[] { PointTransformer.class }, (o, m, args) -> {
            final double x = (Float) args[0] * sx, y = (Float) args[1] * sy;
            return (long) Float.floatToRawIntBits((float) (x * cos - y * sin)) << 32
                    | Float.floatToRawIntBits((float) (x * sin + y * cos)) & 0xffffffffL;
        });
        return p.transformed(t);
    }

    public static void main(String[] args) {
        final RoundedPolygon.Companion c = RoundedPolygon.Companion;
        final RoundedPolygon[] shapes = {
            custom(10, false, new P(0.193, 0.277, 0.053), new P(0.176, 0.055, 0.053)),
            transform(ShapesKt.star(c, 9, 1f, .8f, new CornerRounding(.5f, 0)), 1, 1, -90),
            custom(1, true, new P(0.5, -0.009, 0.172), new P(1.03, 0.365, 0.164), new P(0.828, 0.97, 0.169)),
            custom(2, true, new P(0.961, 0.039, 0.426), new P(1.001, 0.428), new P(1.0, 0.609, 1.0)),
            ShapesKt.star(c, 8, 1f, .8f, new CornerRounding(.15f, 0)),
            custom(4, false, new P(1.237, 1.236, 0.258), new P(0.5, 0.918, 0.233)),
            transform(ShapesKt.circle(c), 1, 0.64, -45),
        };
        float scale = 1;
        for (int i = 0; i < shapes.length; i++) {
            shapes[i] = shapes[i].normalized();
            final float[] b = shapes[i].calculateBounds(), m = shapes[i].calculateMaxBounds(new float[4]);
            scale = Math.min(scale, Math.max((b[2] - b[0]) / (m[2] - m[0]), (b[3] - b[1]) / (m[3] - m[1])));
        }
        final StringBuilder s = new StringBuilder("package es.raul.asteroid.bloqueo;\n\n"
                + "/**\n * Generado por gen/MorphGen.java con androidx.graphics:graphics-shapes 1.0.1\n"
                + " * (The Android Open Source Project, Apache License 2.0). No editar a mano.\n *\n"
                + " * Por transformación, la figura de salida y la de llegada: un punto de inicio y\n"
                + " * seis números por curva.\n */\nfinal class Morphs {\n"
                + "    static final float SCALE = " + scale + "f;\n\n    static final float[][] FROM = new float[7][], TO = new float[7][];\n\n    static {\n");
        for (int i = 0; i < 7; i++) s.append("        morph" + i + "();\n");
        s.append("    }\n");
        for (int i = 0; i < 7; i++) {
            final Morph m = new Morph(shapes[i], shapes[(i + 1) % 7]);
            s.append("\n    private static void morph" + i + "() {\n");
            for (int end = 0; end < 2; end++) {
                final List<Cubic> cubics = m.asCubics(end);
                s.append("        " + (end == 0 ? "FROM" : "TO") + "[" + i + "] = new float[] {\n            ");
                s.append(f(cubics.get(0).getAnchor0X()) + f(cubics.get(0).getAnchor0Y()));
                for (Cubic q : cubics) {
                    s.append("\n            " + f(q.getControl0X()) + f(q.getControl0Y()) + f(q.getControl1X())
                            + f(q.getControl1Y()) + f(q.getAnchor1X()) + f(q.getAnchor1Y()));
                }
                s.append("\n        };\n");
                if (end == 0) System.err.println(i + ": " + cubics.size() + " curvas");
            }
            s.append("    }\n");
        }
        System.out.print(s + "}\n");
    }

    static String f(float v) { return String.format(Locale.ROOT, "%.5ff, ", v); }
}
