package es.raul.asteroid.actualizaciones;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.View;

/** Barra de progreso redondeada. */
final class BarView extends View {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final int back;
    private final int front;
    private float part;

    BarView(Context context, int back, int front) {
        super(context);
        this.back = back;
        this.front = front;
    }

    void set(float value) {
        part = Math.max(0, Math.min(1, value));
        invalidate();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float h = getHeight(), w = getWidth();
        paint.setColor(back);
        canvas.drawRoundRect(0, 0, w, h, h / 2, h / 2, paint);
        paint.setColor(front);
        canvas.drawRoundRect(0, 0, h + (w - h) * part, h, h / 2, h / 2, paint);
    }
}
