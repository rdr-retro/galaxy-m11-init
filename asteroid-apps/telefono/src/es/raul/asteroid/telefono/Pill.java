package es.raul.asteroid.telefono;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.drawable.Drawable;
import android.os.SystemClock;
import android.view.MotionEvent;
import android.view.View;

/**
 * Botón de Material 3 Expressive: una píldora que al pulsarla cierra las esquinas
 * con un muelle. Lleva una tecla con sus letras, o un icono.
 */
final class Pill extends View {
    private static final long SETTLE = 450, HOLD = 500;

    /** `held` es una pulsación larga. */
    interface Press { void on(boolean held); }

    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF box = new RectF();
    private final float dp;
    private final int back, ink, faint;
    private final Press press;
    private String key, letters;
    private Drawable icon;
    private boolean down, held;
    private float from, to;
    private long since;
    private final Runnable hold = this::hold;

    Pill(Context c, int back, int ink, int faint, Press press) {
        super(c);
        dp = c.getResources().getDisplayMetrics().density;
        this.back = back;
        this.ink = ink;
        this.faint = faint;
        this.press = press;
        paint.setTextAlign(Paint.Align.CENTER);
        setOnClickListener(v -> press.on(false));
    }

    Pill key(String key, String letters) {
        this.key = key;
        this.letters = letters;
        setContentDescription(key);
        return this;
    }

    Pill icon(int icon, int name) {
        this.icon = getContext().getDrawable(icon);
        setContentDescription(getContext().getString(name));
        return this;
    }

    private float shape() {
        double t = (SystemClock.uptimeMillis() - since) / 1000.0;
        if (since == 0 || t * 1000 >= SETTLE) return to;
        // Amortiguación 0,6 y rigidez 800, el muelle rápido de Material 3 Expressive.
        double k = 1 - Math.exp(-16.97056 * t) * (Math.cos(22.62742 * t) + 0.75 * Math.sin(22.62742 * t));
        return (float) (from + (to - from) * k);
    }

    private void set(boolean on) {
        from = shape();
        to = on ? 1 : 0;
        down = on;
        since = SystemClock.uptimeMillis();
        invalidate();
    }

    private void hold() {
        if (!down || held) return;
        held = true;
        press.on(true);
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN -> {
                held = false;
                set(true);
                postDelayed(hold, HOLD);
            }
            case MotionEvent.ACTION_UP -> {
                removeCallbacks(hold);
                set(false);
                boolean inside = e.getX() >= 0 && e.getX() < getWidth() && e.getY() >= 0 && e.getY() < getHeight();
                if (inside && !held) performClick();
            }
            case MotionEvent.ACTION_CANCEL -> {
                removeCallbacks(hold);
                set(false);
            }
            default -> { }
        }
        return true;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float w = getWidth(), h = getHeight(), round = Math.min(w, h) / 2;
        float corner = Math.max(0, Math.min(round, round + (16 * dp - round) * shape()));
        box.set(0, 0, w, h);
        paint.setColor(back);
        canvas.drawRoundRect(box, corner, corner, paint);
        if (down) {
            paint.setColor(ink & 0xFFFFFF | 0x1F000000);
            canvas.drawRoundRect(box, corner, corner, paint);
        }
        float cx = w / 2, cy = h / 2;
        if (icon != null) {
            int half = (int) (14 * dp);
            icon.setBounds((int) cx - half, (int) cy - half, (int) cx + half, (int) cy + half);
            icon.draw(canvas);
        } else {
            paint.setColor(ink);
            paint.setTextSize(30 * dp);
            canvas.drawText(key, cx, cy + (letters.isEmpty() ? 11 : 6) * dp, paint);
            paint.setColor(faint);
            paint.setTextSize(12 * dp);
            canvas.drawText(letters, cx, cy + 23 * dp, paint);
        }
        if (SystemClock.uptimeMillis() - since < SETTLE) postInvalidateOnAnimation();
    }
}
