package es.raul.asteroid.wifi;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.View;

/** Interruptor de Android 17: lleno al encender, con borde al apagar. */
final class PowerView extends View {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final int accent;
    private final int faint;
    private final int thumb;
    private boolean on;

    PowerView(Context context, int accent, int faint, int thumb) {
        super(context);
        this.accent = accent;
        this.faint = faint;
        this.thumb = thumb;
    }

    boolean on() { return on; }

    void set(boolean value) {
        if (value == on) return;
        on = value;
        invalidate();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float w = getWidth(), h = getHeight(), line = h / 16;
        paint.setStyle(on ? Paint.Style.FILL : Paint.Style.STROKE);
        paint.setStrokeWidth(line);
        paint.setColor(on ? accent : faint);
        canvas.drawRoundRect(line, line, w - line, h - line, h / 2, h / 2, paint);
        paint.setStyle(Paint.Style.FILL);
        paint.setColor(on ? thumb : faint);
        canvas.drawCircle(on ? w - h / 2 : h / 2, h / 2, on ? h * 0.36f : h * 0.26f, paint);
    }
}
