package android.view;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.Bridge;
import android.util.AttributeSet;

/** Vista que enseña lo que llega a una SurfaceTexture. */
public class TextureView extends View {
    public interface SurfaceTextureListener {
        void onSurfaceTextureAvailable(SurfaceTexture t, int width, int height);
        void onSurfaceTextureSizeChanged(SurfaceTexture t, int width, int height);
        boolean onSurfaceTextureDestroyed(SurfaceTexture t);
        void onSurfaceTextureUpdated(SurfaceTexture t);
    }
    private SurfaceTexture texture;
    private SurfaceTextureListener listener;
    private final Matrix transform = new Matrix();
    private boolean opaque = true, told, waiting, mirror;
    private int turn = -1;

    public TextureView(Context c) { super(c); }
    public TextureView(Context c, AttributeSet a) { super(c, a); }
    public TextureView(Context c, AttributeSet a, int s) { super(c, a, s); }
    public TextureView(Context c, AttributeSet a, int s, int r) { super(c, a, s, r); }

    @Override protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        super.onSizeChanged(w, h, oldw, oldh);
        if (told && listener != null) listener.onSurfaceTextureSizeChanged(texture, w, h);
        tell(); place();
    }
    /** En Android se avisa al dibujarla por primera vez: con tamaño y fuera de onLayout. */
    private void tell() {
        if (told || waiting || listener == null || getWidth() == 0 || getHeight() == 0) return;
        waiting = true;
        post(() -> {
            waiting = false;
            if (told || listener == null) return;
            if (texture == null) { texture = new SurfaceTexture(false); texture.attach(this); }
            told = true;
            listener.onSurfaceTextureAvailable(texture, getWidth(), getHeight());
        });
    }
    @Override protected void onAttachedToWindow() { super.onAttachedToWindow(); tell(); }
    @Override protected void onDetachedFromWindow() {
        super.onDetachedFromWindow();
        SurfaceTexture t = texture;
        if (t == null) return;
        texture = null; turn = -1;
        boolean free = !told || listener == null || listener.onSurfaceTextureDestroyed(t);
        told = false;
        t.attach(null);
        if (free) t.release();
    }

    /** Oculto: imagen nueva. */
    public void frame(int turn, boolean mirror) {
        this.turn = turn; this.mirror = mirror;
        place();
        if (listener != null && told) listener.onSurfaceTextureUpdated(texture);
    }
    /** De un punto de la vista a la imagen del sensor, que viene girada. */
    private void place() {
        if (turn < 0 || getWidth() == 0 || getHeight() == 0) return;
        Matrix back = new Matrix();
        if (!transform.invert(back)) return;
        float[] v = new float[9];
        back.postScale(1f / getWidth(), 1f / getHeight());
        back.getValues(v);
        // x = v0 X + v1 Y + v2; y = v3 X + v4 Y + v5, de 0 a 1 y ya derecha.
        float xa = v[0], xb = v[1], xc = v[2], ya = v[3], yb = v[4], yc = v[5];
        if (mirror) { xa = -xa; xb = -xb; xc = 1 - xc; }
        float[] m;
        switch (turn) {
            case 90: m = new float[] { ya, -xa, yb, -xb, yc, 1 - xc }; break;
            case 180: m = new float[] { -xa, -ya, -xb, -yb, 1 - xc, 1 - yc }; break;
            case 270: m = new float[] { -ya, xa, -yb, xb, 1 - yc, xc }; break;
            default: m = new float[] { xa, ya, xb, yb, xc, yc };
        }
        Bridge.show(this, m);
    }

    public SurfaceTexture getSurfaceTexture() { return texture; }
    public void setSurfaceTexture(SurfaceTexture t) {
        if (t == null) throw new NullPointerException("surfaceTexture must not be null");
        if (texture != null && texture != t) { texture.attach(null); texture.release(); }
        texture = t; told = true; t.attach(this);
    }
    public SurfaceTextureListener getSurfaceTextureListener() { return listener; }
    public void setSurfaceTextureListener(SurfaceTextureListener l) { listener = l; tell(); }
    public boolean isAvailable() { return texture != null; }
    public void setTransform(Matrix m) { transform.reset(); if (m != null) transform.set(m); place(); }
    public Matrix getTransform(Matrix m) { if (m == null) m = new Matrix(); m.set(transform); return m; }
    public boolean isOpaque() { return opaque; }
    public void setOpaque(boolean o) { opaque = o; }
    /** Sin acceso todavía a la imagen que guarda la GPU: en negro. */
    public Bitmap getBitmap() { return getBitmap(getWidth(), getHeight()); }
    public Bitmap getBitmap(int w, int h) {
        if (texture == null || w <= 0 || h <= 0) return null;
        return getBitmap(Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888));
    }
    public Bitmap getBitmap(Bitmap b) { if (b != null) b.eraseColor(0xff000000); return b; }
    public Canvas lockCanvas() { return null; }
    public Canvas lockCanvas(android.graphics.Rect r) { return null; }
    public void unlockCanvasAndPost(Canvas c) {}
    @Override public CharSequence getAccessibilityClassName() { return TextureView.class.getName(); }
}
