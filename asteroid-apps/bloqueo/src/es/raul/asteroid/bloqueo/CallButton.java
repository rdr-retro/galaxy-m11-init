package es.raul.asteroid.bloqueo;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.drawable.Drawable;
import android.os.SystemClock;
import android.util.AttributeSet;
import android.view.MotionEvent;
import android.view.View;

/**
 * Botón de Material 3 Expressive: redondo en reposo, y al pulsarlo o activarlo
 * sus esquinas se cierran con un muelle. Lleva un icono con su nombre debajo, o
 * una tecla del marcador.
 */
public class CallButton extends View {

    /** Lo que tarda el muelle en quedarse quieto. */
    private static final long SETTLE = 450;

    private final Paint mPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF mBox = new RectF();
    private Drawable mIcon, mIconOn;
    private String mLabel, mKey, mLetters;
    private int mColor = 0x33FFFFFF;
    private boolean mOn, mPressed, mOnTouch;
    /** De dónde viene la forma y desde cuándo: 0 redondo, 1 cuadrado. */
    private float mFrom, mTo, mOnFrom;
    private long mSince;

    public CallButton(Context context) {
        this(context, null);
    }

    public CallButton(Context context, AttributeSet attrs) {
        super(context, attrs);
        mPaint.setTextAlign(Paint.Align.CENTER);
        setClickable(true);
    }

    /** `color` es el del fondo de la pantalla: el del icono cuando está activo. */
    void setAction(int icon, int label, int color) {
        mIcon = getContext().getDrawable(icon);
        mIconOn = getContext().getDrawable(icon).mutate();
        mIconOn.setTint(color);
        mLabel = getContext().getString(label);
        setContentDescription(mLabel);
    }

    /** El fondo ha cambiado de color: el icono encendido va con él. */
    void setBack(int color) {
        mIconOn.setTint(color);
        if (mOn) invalidate();
    }

    /** Un botón de un solo color, sin nombre debajo. */
    void setSolid(int icon, int label, int color) {
        setAction(icon, label, color);
        mLabel = null;
        mColor = color;
    }

    /** Tecla del marcador. Actúa al tocarla, no al soltarla. */
    void setKey(String key, String letters) {
        mKey = key;
        mLetters = letters;
        mOnTouch = true;
        setContentDescription(key);
    }

    boolean isOn() {
        return mOn;
    }

    void setOn(boolean on) {
        if (on == mOn) return;
        final float shown = tint();
        change(on, mPressed);
        mOnFrom = shown;
    }

    private void change(boolean on, boolean pressed) {
        final float shape = shape(), tint = tint();
        mOn = on;
        mPressed = pressed;
        mFrom = shape;
        mOnFrom = tint;
        mTo = pressed ? 1 : on ? 0.75f : 0;
        mSince = SystemClock.uptimeMillis();
        invalidate();
    }

    private float shape() {
        final double t = (SystemClock.uptimeMillis() - mSince) / 1000.0;
        if (mSince == 0 || t * 1000 >= SETTLE) return mTo;
        // Amortiguación 0,6 y rigidez 800: el muelle rápido de Material 3 Expressive.
        final double k = 1 - Math.exp(-16.97056 * t) * (Math.cos(22.62742 * t) + 0.75 * Math.sin(22.62742 * t));
        return (float) (mFrom + (mTo - mFrom) * k);
    }

    private float tint() {
        final float k = Math.min(1, (SystemClock.uptimeMillis() - mSince) / 150f);
        return mOnFrom + ((mOn ? 1 : 0) - mOnFrom) * k;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                change(mOn, true);
                if (mOnTouch) performClick();
                return true;
            case MotionEvent.ACTION_UP:
                final boolean inside = event.getX() >= 0 && event.getX() < getWidth()
                        && event.getY() >= 0 && event.getY() < getHeight();
                change(mOn, false);
                if (inside && !mOnTouch) performClick();
                return true;
            case MotionEvent.ACTION_CANCEL:
                change(mOn, false);
                return true;
        }
        return true;
    }

    private static int blend(int a, int b, float t) {
        int out = 0;
        for (int shift = 24; shift >= 0; shift -= 8) {
            final int from = a >>> shift & 0xFF, to = b >>> shift & 0xFF;
            out = out << 8 | (int) (from + (to - from) * t);
        }
        return out;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        final float dp = getResources().getDisplayMetrics().density;
        final float w = getWidth(), bottom = mLabel == null ? getHeight() : getHeight() - 28 * dp;
        final float wide = mLabel == null ? w : Math.min(w - 8 * dp, 72 * dp);
        final float shape = shape(), tint = tint();
        mBox.set((w - wide) / 2, 0, (w + wide) / 2, bottom);
        final float round = Math.min(wide, bottom) / 2;
        final float corner = Math.max(0, Math.min(round, round + (16 * dp - round) * shape));
        mPaint.setColor(blend(mColor, 0xFFFFFFFF, tint));
        canvas.drawRoundRect(mBox, corner, corner, mPaint);
        if (mPressed) {
            mPaint.setColor(0x29FFFFFF);
            canvas.drawRoundRect(mBox, corner, corner, mPaint);
        }

        final float cx = w / 2, cy = bottom / 2;
        mPaint.setColor(0xFFFFFFFF);
        if (mKey != null) {
            mPaint.setTextSize(28 * dp);
            canvas.drawText(mKey, cx, cy + (mLetters.isEmpty() ? 10 : 5) * dp, mPaint);
            mPaint.setTextSize(11 * dp);
            canvas.drawText(mLetters, cx, cy + 20 * dp, mPaint);
        } else if (mIcon != null) {
            final Drawable icon = tint > 0.5f ? mIconOn : mIcon;
            final int half = (int) (14 * dp);
            icon.setBounds((int) cx - half, (int) cy - half, (int) cx + half, (int) cy + half);
            icon.draw(canvas);
        }
        if (mLabel != null) {
            mPaint.setTextSize(13 * dp);
            canvas.drawText(mLabel, cx, getHeight() - 8 * dp, mPaint);
        }
        if (SystemClock.uptimeMillis() - mSince < SETTLE) postInvalidateOnAnimation();
    }
}
