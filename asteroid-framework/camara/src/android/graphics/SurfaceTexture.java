package android.graphics;

import android.os.Handler;
import android.util.Size;
import android.view.TextureView;

/** Donde deja la cámara la vista previa. La imagen no pasa por aquí: la dibuja la GPU. */
public class SurfaceTexture {
    public interface OnFrameAvailableListener { void onFrameAvailable(SurfaceTexture t); }
    public static class OutOfResourcesException extends Exception {
        public OutOfResourcesException() {}
        public OutOfResourcesException(String name) { super(name); }
    }
    private int width = 640, height = 480, turn;
    private boolean released, mirror;
    private long stamp;
    private OnFrameAvailableListener listener;
    private Handler handler;
    private TextureView view;
    public SurfaceTexture(int name) {}
    public SurfaceTexture(int name, boolean single) {}
    public SurfaceTexture(boolean single) {}
    public void setOnFrameAvailableListener(OnFrameAvailableListener l) { setOnFrameAvailableListener(l, null); }
    public void setOnFrameAvailableListener(OnFrameAvailableListener l, Handler h) { listener = l; handler = h; }
    public void setDefaultBufferSize(int w, int h) { width = w; height = h; }
    public void updateTexImage() {}
    public void releaseTexImage() {}
    public void attachToGLContext(int name) {}
    public void detachFromGLContext() {}
    public void getTransformMatrix(float[] m) { android.opengl.Matrix.setIdentityM(m, 0); }
    public long getTimestamp() { return stamp; }
    public int getDataSpace() { return 0; }
    public void release() { released = true; }
    public boolean isReleased() { return released; }

    // Para camera2 y TextureView.
    /** Oculto: tamaño pedido. */
    public Size bufferSize() { return new Size(width, height); }
    /** Oculto: quién la enseña. */
    public void attach(TextureView v) { view = v; }
    /** Oculto: ha llegado una imagen de un sensor girado `turn` grados. */
    public void frame(int turn, boolean mirror) {
        if (released) return;
        stamp = System.nanoTime();
        this.turn = turn; this.mirror = mirror;
        if (view != null) view.frame(turn, mirror);
        OnFrameAvailableListener l = listener;
        if (l != null) { if (handler != null) handler.post(() -> l.onFrameAvailable(this)); else l.onFrameAvailable(this); }
    }
}
