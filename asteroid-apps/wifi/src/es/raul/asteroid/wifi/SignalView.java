package es.raul.asteroid.wifi;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.view.View;

/** El abanico de cobertura: tantas rayas marcadas como señal, de 0 a 4. */
final class SignalView extends View {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF arc = new RectF();
    private final int level;
    private final int color;

    SignalView(Context context, int level, int color) {
        super(context);
        this.level = level;
        this.color = color;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float w = getWidth(), cx = w / 2, base = getHeight() * 0.86f;
        for (int i = 0; i < 4; i++) {
            paint.setColor(i < level ? color : color & 0xFFFFFF | 0x40000000);
            if (i == 0) {
                paint.setStyle(Paint.Style.FILL);
                canvas.drawCircle(cx, base - w * 0.04f, w * 0.08f, paint);
                continue;
            }
            float r = w * 0.21f * i;
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(w * 0.1f);
            arc.set(cx - r, base - r, cx + r, base + r);
            canvas.drawArc(arc, 225, 90, false, paint);
        }
    }
}
