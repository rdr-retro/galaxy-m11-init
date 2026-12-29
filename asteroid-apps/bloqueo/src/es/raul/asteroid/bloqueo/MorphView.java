package es.raul.asteroid.bloqueo;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.drawable.Drawable;
import android.os.SystemClock;
import android.util.AttributeSet;
import android.view.View;

/**
 * La transformación de figuras de Material 3 Expressive, en grande: las siete
 * figuras de su indicador de espera, con su muelle, su giro y sus tiempos. Aquí
 * cambia además de color y lleva un icono dentro.
 */
public class MorphView extends View {

    /** De LoadingIndicator.kt: cada figura, 650 ms; una vuelta, 4666 ms. */
    private static final long STEP = 650, TURN = 4666;
    private static final int[] COLORS = {
        0xFF1E8E3E, 0xFF00796B, 0xFF1A73E8, 0xFF7B4FD6, 0xFFC2378B, 0xFFE8710A,
    };

    private final Paint mPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path mPath = new Path();
    private float[] mPoints = new float[0];
    private final Drawable mIcon;
    private long mStart, mStopped;
    /**
     * Liquid Glass en la forma que morfea (orden de Raúl
     * 2026-12-28): en Asteroid la figura se pinta con alfa bajo y
     * el sistema compone el cristal dentro de su forma real de
     * este frame, con el color de la figura como tinte; el cristal
     * acompaña el cambio de forma sin saltos. Sin la feature
     * (Android normal), figura sólida de siempre.
     */
    private final boolean mGlass;
    private int mTint;

    public MorphView(Context context, AttributeSet attrs) {
        super(context, attrs);
        mIcon = context.getDrawable(R.drawable.ic_jog_dial_answer);
        mGlass = context.getPackageManager()
                .hasSystemFeature("es.raul.asteroid.liquid_glass");
    }

    /** spring(dampingRatio = 0.6, stiffness = 200) de 0 a 1, a los `t` segundos. */
    private static float spring(double t) {
        return (float) (1 - Math.exp(-8.48528 * t) * (Math.cos(11.31371 * t) + 0.75 * Math.sin(11.31371 * t)));
    }

    private static int blend(int a, int b, float t) {
        final float k = Math.max(0, Math.min(1, t));
        int out = 0xFF;
        for (int shift = 16; shift >= 0; shift -= 8) {
            final int from = a >> shift & 0xFF, to = b >> shift & 0xFF;
            out = out << 8 | (int) (from + (to - from) * k);
        }
        return out;
    }

    /** Ya no suena: se queda como está. */
    void settle() {
        mStopped = SystemClock.uptimeMillis();
        invalidate();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        final long now = mStopped != 0 ? mStopped : SystemClock.uptimeMillis();
        if (mStart == 0) mStart = now;
        final long elapsed = now - mStart;
        final int step = (int) (elapsed / STEP);
        final float k = spring(elapsed % STEP / 1000.0);

        final float[] from = Morphs.FROM[step % 7], to = Morphs.TO[step % 7];
        final int n = from.length;
        if (mPoints.length < n) mPoints = new float[n];
        final float[] p = mPoints;
        float left = 9, top = 9, right = -9, bottom = -9;
        for (int i = 0; i < n; i += 2) {
            final float x = from[i] + (to[i] - from[i]) * k, y = from[i + 1] + (to[i + 1] - from[i + 1]) * k;
            p[i] = x;
            p[i + 1] = y;
            if (x < left) left = x;
            if (x > right) right = x;
            if (y < top) top = y;
            if (y > bottom) bottom = y;
        }
        final float w = getWidth(), h = getHeight(), size = Math.min(w, h) * Morphs.SCALE;
        final float dx = w / 2 - size * (left + right) / 2, dy = h / 2 - size * (top + bottom) / 2;
        for (int i = 0; i < n; i += 2) {
            p[i] = p[i] * size + dx;
            p[i + 1] = p[i + 1] * size + dy;
        }
        mPath.rewind();
        mPath.moveTo(p[0], p[1]);
        for (int i = 2; i < n; i += 6) mPath.cubicTo(p[i], p[i + 1], p[i + 2], p[i + 3], p[i + 4], p[i + 5]);
        mPath.close();
        final int color = blend(COLORS[step % COLORS.length], COLORS[(step + 1) % COLORS.length], k);
        if (mGlass) {
            // Alfa 24: el fondo se ve tras el cristal y el sistema
            // escala ese alfa a la cobertura de la forma. El tinte
            // es el color de la figura en este frame.
            mPaint.setColor(color & 0x00ffffff | 24 << 24);
            final int tint = color & 0x00ffffff | 0xb3 << 24;
            if (tint != mTint) {
                mTint = tint;
                setTag("asteroid:liquid-glass-mask;canvas=24;tint=0x"
                        + Integer.toHexString(tint));
            }
        } else {
            mPaint.setColor(color);
        }
        canvas.save();
        canvas.rotate((k + step + 1) * 90 % 360 + elapsed % TURN * 360f / TURN, w / 2, h / 2);
        canvas.drawPath(mPath, mPaint);
        canvas.restore();

        final int half = (int) (size * 0.18f), cx = (int) (w / 2), cy = (int) (h / 2);
        mIcon.setBounds(cx - half, cy - half, cx + half, cy + half);
        mIcon.draw(canvas);
        if (mStopped == 0) postInvalidateOnAnimation();
    }
}
