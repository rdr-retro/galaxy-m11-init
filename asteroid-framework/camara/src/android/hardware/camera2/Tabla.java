package android.hardware.camera2;

import android.graphics.Rect;
import android.hardware.camera2.params.Face;
import android.hardware.camera2.params.MeteringRectangle;
import android.location.Location;
import android.util.Range;
import android.util.Rational;
import android.util.Size;
import android.util.SizeF;

/** Lo que cuenta el controlador, una clave por línea: número tipo v,v,... */
final class Tabla {
    private final String text;
    Tabla(String text) { this.text = "\n" + text; }

    /** Solo se busca lo que se pide: en cada imagen llegan veinte datos y las apps miran dos. */
    private String[] row(int tag) {
        String k = "\n" + Integer.toHexString(tag) + " ";
        int i = tag == 0 ? -1 : text.indexOf(k);
        if (i < 0) return null;
        i = text.indexOf(' ', i + k.length()) + 1;
        String v = text.substring(i, text.indexOf('\n', i));
        return v.isEmpty() ? new String[0] : v.split(",");
    }
    int[] ints(int tag) {
        String[] v = row(tag);
        int[] r = new int[v == null ? 0 : v.length];
        for (int i = 0; i < r.length; i++) r[i] = Integer.parseInt(v[i]);
        return r;
    }
    private static Rational rational(String s) {
        int i = s.indexOf('/');
        return new Rational(Integer.parseInt(s.substring(0, i)), Integer.parseInt(s.substring(i + 1)));
    }
    private static Rect rect(int[] n, int i) { return new Rect(n[i], n[i + 1], n[i] + n[i + 2], n[i + 1] + n[i + 3]); }

    Object get(Dato k) {
        if (k.kind == 'V') return new Face[0];
        if (k.kind == '-' || k.kind == 'O') return null;
        String[] v = row(k.tag);
        if (v == null || v.length == 0) return null;
        switch (k.kind) {
            case 'I': return Integer.valueOf(v[0]);
            case '0': case '1': case '2': return Integer.valueOf(v[k.kind - '0']);
            case 'Z': return !v[0].equals("0");
            case 'B': return Byte.valueOf((byte) Integer.parseInt(v[0]));
            case 'J': return Long.valueOf(v[0]);
            case 'F': return Float.valueOf(v[0]);
            case 'Q': return rational(v[0]);
            case 'L': return new Range<>(Long.valueOf(v[0]), Long.valueOf(v[1]));
            case 'G': return new Range<>(Float.valueOf(v[0]), Float.valueOf(v[1]));
            case 'P': return new SizeF(Float.parseFloat(v[0]), Float.parseFloat(v[1]));
            case 'T': {
                StringBuilder b = new StringBuilder();
                for (String s : v) if (!s.equals("0")) b.append((char) Integer.parseInt(s));
                return b.toString();
            }
            case 'f': { float[] r = new float[v.length]; for (int i = 0; i < r.length; i++) r[i] = Float.parseFloat(v[i]); return r; }
            case 'j': { long[] r = new long[v.length]; for (int i = 0; i < r.length; i++) r[i] = Long.parseLong(v[i]); return r; }
            case 'z': { boolean[] r = new boolean[v.length]; for (int i = 0; i < r.length; i++) r[i] = !v[i].equals("0"); return r; }
        }
        int[] n = ints(k.tag);
        switch (k.kind) {
            case 'i': return n;
            case 'S': return new Size(n[0], n[1]);
            case 's': { Size[] r = new Size[n.length / 2]; for (int i = 0; i < r.length; i++) r[i] = new Size(n[2 * i], n[2 * i + 1]); return r; }
            case 'R': return new Range<>(n[0], n[1]);
            case 'r': { Range<?>[] r = new Range[n.length / 2]; for (int i = 0; i < r.length; i++) r[i] = new Range<>(n[2 * i], n[2 * i + 1]); return r; }
            case 'X': return n.length < 4 ? null : rect(n, 0);
            case 'x': { Rect[] r = new Rect[n.length / 4]; for (int i = 0; i < r.length; i++) r[i] = rect(n, 4 * i); return r; }
            case 'M': {
                MeteringRectangle[] r = new MeteringRectangle[n.length / 5];
                for (int i = 0; i < r.length; i++) r[i] = new MeteringRectangle(n[5 * i], n[5 * i + 1], n[5 * i + 2] - n[5 * i], n[5 * i + 3] - n[5 * i + 1], n[5 * i + 4]);
                return r;
            }
        }
        return null;
    }

    /** Un ajuste de la app, para el motor. */
    static void put(StringBuilder b, Dato k, Object v) {
        if (k.kind == 'O') {
            Location l = (Location) v;
            b.append("70000 4 ").append(l.getLatitude()).append(',').append(l.getLongitude()).append(',').append(l.getAltitude()).append(';');
            b.append("70002 3 ").append(l.getTime() / 1000).append(';');
            return;
        }
        if (k.tag == 0) return;
        StringBuilder t = new StringBuilder();
        if (v instanceof Boolean) t.append((Boolean) v ? 1 : 0);
        else if (v instanceof Number) t.append(k.kind == 'B' ? ((Number) v).intValue() & 255 : v);
        else if (v instanceof Range) t.append(((Range<?>) v).getLower()).append(',').append(((Range<?>) v).getUpper());
        else if (v instanceof Size) t.append(((Size) v).getWidth()).append(',').append(((Size) v).getHeight());
        else if (v instanceof Rect) { Rect r = (Rect) v; t.append(r.left).append(',').append(r.top).append(',').append(r.width()).append(',').append(r.height()); }
        else if (v instanceof int[]) for (int i : (int[]) v) t.append(t.length() > 0 ? "," : "").append(i);
        else if (v instanceof MeteringRectangle[]) for (MeteringRectangle m : (MeteringRectangle[]) v)
            t.append(t.length() > 0 ? "," : "").append(m.getX()).append(',').append(m.getY()).append(',').append(m.getX() + m.getWidth()).append(',')
                .append(m.getY() + m.getHeight()).append(',').append(m.getMeteringWeight());
        if (t.length() > 0) b.append(Integer.toHexString(k.tag)).append(' ').append(k.type).append(' ').append(t).append(';');
    }
}
