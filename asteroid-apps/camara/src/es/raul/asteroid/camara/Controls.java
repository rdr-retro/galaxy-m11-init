package es.raul.asteroid.camara;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.view.MotionEvent;
import android.view.View;

/**
 * Controles de captura estilo Android 17: una píldora ancha para la foto y
 * un círculo rojo para grabar, sobre la imagen en directo. Arriba, un
 * círculo por cada cámara detectada; tocar uno cambia a esa cámara.
 */
final class Controls extends View {
    interface Press { void photo(); void record(); void camera(int index); }

    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF pill = new RectF();
    private final float dp;
    private final Press press;
    private String[] cameras = new String[0];
    private int active = -1;
    private int down; // 1 píldora, 2 círculo rojo, 3+n cámara n
    private boolean recording;

    /** Grabando: el círculo rojo lleva un cuadrado blanco de parar. */
    void setRecording(boolean recording) {
        this.recording = recording;
        invalidate();
    }

    Controls(Context c, Press press) {
        super(c);
        dp = c.getResources().getDisplayMetrics().density;
        this.press = press;
        // Sin esto el sistema ni nos entrega el toque: la vista no
        // cuenta como pulsable y la píldora no hacía foto en el M11.
        setClickable(true);
        setContentDescription(c.getString(R.string.photo));
    }

    /** Las cámaras detectadas de verdad, con su etiqueta, y cuál se usa. */
    void setCameras(String[] labels, int active) {
        cameras = labels == null ? new String[0] : labels;
        this.active = active;
        invalidate();
    }

    private float pillW() { return 132 * dp; }
    private float pillH() { return 64 * dp; }
    private float recordR() { return 16 * dp; }
    // En vertical, los controles van abajo y centrados. En horizontal se
    // giran 90 grados y pasan a la derecha: la píldora queda vertical, el
    // círculo rojo debajo de ella y las cámaras en columna a su izquierda,
    // como en una cámara de verdad al girar el teléfono. «Modo» y
    // «Ajustes» van arriba a la derecha, fuera de esta vista y sin
    // superponerse con estos controles.
    private boolean landscape() { return getWidth() > getHeight(); }
    private float pillCx() {
        return landscape() ? getWidth() - 80 * dp : getWidth() / 2f - 42 * dp;
    }
    private float pillCy() {
        return landscape() ? getHeight() / 2f - 42 * dp : getHeight() - 80 * dp;
    }
    private float recordCx() {
        return landscape() ? getWidth() - 80 * dp
                : pillCx() + pillW() / 2 + 42 * dp;
    }
    private float recordCy() {
        return landscape() ? getHeight() / 2f + 66 * dp : pillCy();
    }
    private float lensR() { return 17 * dp; }
    private float lensCx(int i) {
        float step = 48 * dp;
        return landscape() ? getWidth() - 158 * dp
                : getWidth() / 2f + (i - (cameras.length - 1) / 2f) * step;
    }
    private float lensCy(int i) {
        float step = 48 * dp;
        return landscape()
                ? getHeight() / 2f + (i - (cameras.length - 1) / 2f) * step
                : getHeight() - 158 * dp;
    }
    private void updatePill() {
        float w = landscape() ? pillH() : pillW();
        float h = landscape() ? pillW() : pillH();
        pill.set(pillCx() - w / 2, pillCy() - h / 2, pillCx() + w / 2, pillCy() + h / 2);
    }
    private int lensAt(float x, float y) {
        for (int i = 0; i < cameras.length; i++) {
            if (Math.hypot(x - lensCx(i), y - lensCy(i)) <= lensR() + 7 * dp) return i;
        }
        return -1;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        // Un círculo por cada cámara detectada; el activo va relleno.
        paint.setTextAlign(Paint.Align.CENTER);
        paint.setTextSize(15 * dp);
        for (int i = 0; i < cameras.length; i++) {
            float x = lensCx(i), y = lensCy(i);
            boolean on = i == active;
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(on ? 0xFFFFFFFF : 0x66000000);
            canvas.drawCircle(x, y, lensR(), paint);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(2 * dp);
            paint.setColor(0xFFFFFFFF);
            canvas.drawCircle(x, y, lensR() - dp, paint);
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(on ? 0xFF000000 : 0xFFFFFFFF);
            Paint.FontMetrics fm = paint.getFontMetrics();
            canvas.drawText(cameras[i], x, y - (fm.ascent + fm.descent) / 2, paint);
        }

        float cx = pillCx(), cy = pillCy();
        // Píldora de captura: blanca mate al 100%, con una línea negra en
        // medio, no muy gruesa y con los bordes redondeados. En horizontal
        // va girada 90 grados: píldora y línea en vertical.
        float w = landscape() ? pillH() : pillW();
        float h = landscape() ? pillW() : pillH();
        updatePill();
        paint.setStyle(Paint.Style.FILL);
        paint.setColor(down == 1 ? 0xFFD8D8D8 : 0xFFFFFFFF);
        canvas.drawRoundRect(pill, Math.min(w, h) / 2, Math.min(w, h) / 2, paint);
        float lineW = landscape() ? 4 * dp : 48 * dp;
        float lineH = landscape() ? 48 * dp : 4 * dp;
        RectF line = new RectF(cx - lineW / 2, cy - lineH / 2, cx + lineW / 2, cy + lineH / 2);
        paint.setColor(0xFF000000);
        canvas.drawRoundRect(line, Math.min(lineW, lineH) / 2, Math.min(lineW, lineH) / 2, paint);

        // Círculo rojo de grabar, bastante más pequeño, con aro blanco.
        float rx = recordCx(), ry = recordCy();
        paint.setColor(0xFFFFFFFF);
        canvas.drawCircle(rx, ry, recordR() + 3 * dp, paint);
        paint.setColor(down == 2 ? 0xFFB3261E : 0xFFE53935);
        canvas.drawCircle(rx, ry, recordR(), paint);
        if (recording) {
            float half = 6 * dp;
            paint.setColor(0xFFFFFFFF);
            canvas.drawRect(rx - half, ry - half, rx + half, ry + half, paint);
        }
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        updatePill();
        float x = e.getX(), y = e.getY();
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN -> {
                int lens = lensAt(x, y);
                if (lens >= 0) down = 3 + lens;
                else if (pill.contains(x, y)) down = 1;
                else if (Math.hypot(x - recordCx(), y - recordCy()) <= recordR() + 8 * dp) down = 2;
                else down = 0;
                if (down != 0) invalidate();
            }
            case MotionEvent.ACTION_UP -> {
                int was = down;
                down = 0;
                invalidate();
                if (was >= 3 && lensAt(x, y) == was - 3) press.camera(was - 3);
                else if (was == 1 && pill.contains(x, y)) press.photo();
                else if (was == 2 && Math.hypot(x - recordCx(), y - recordCy()) <= recordR() + 8 * dp) press.record();
            }
            case MotionEvent.ACTION_CANCEL -> { down = 0; invalidate(); }
            default -> { }
        }
        return down != 0 || e.getActionMasked() != MotionEvent.ACTION_DOWN;
    }
}
