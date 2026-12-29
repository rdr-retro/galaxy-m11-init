package es.raul.asteroid.instalar;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.View;

/** El dibujo de cada fila: una carpeta, una app o la flecha de volver. */
final class GlyphView extends View {
    static final int FOLDER = 0, APP = 1, UP = 2;

    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final int kind;
    private final int back;
    private final int ink;

    GlyphView(Context context, int kind, int back, int ink) {
        super(context);
        this.kind = kind;
        this.back = back;
        this.ink = ink;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float s = getWidth() / 40f;
        paint.setStyle(Paint.Style.FILL);
        paint.setColor(back);
        canvas.drawCircle(20 * s, 20 * s, 20 * s, paint);
        paint.setColor(ink);
        if (kind == FOLDER) {
            canvas.drawRoundRect(11 * s, 12.5f * s, 20 * s, 20 * s, 2 * s, 2 * s, paint);
            canvas.drawRoundRect(11 * s, 15 * s, 29 * s, 27.5f * s, 2 * s, 2 * s, paint);
            return;
        }
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(2.4f * s);
        paint.setStrokeCap(Paint.Cap.ROUND);
        if (kind == UP) {
            canvas.drawLine(13 * s, 20 * s, 27 * s, 20 * s, paint);
            canvas.drawLine(13 * s, 20 * s, 19 * s, 14 * s, paint);
            canvas.drawLine(13 * s, 20 * s, 19 * s, 26 * s, paint);
            return;
        }
        canvas.drawLine(20 * s, 11 * s, 20 * s, 22 * s, paint);
        canvas.drawLine(15.5f * s, 17.8f * s, 20 * s, 22.3f * s, paint);
        canvas.drawLine(24.5f * s, 17.8f * s, 20 * s, 22.3f * s, paint);
        canvas.drawLine(12.5f * s, 28 * s, 27.5f * s, 28 * s, paint);
    }
}
