package android.media;

import android.hardware.camera2.Bridge;
import android.os.Handler;
import android.os.Looper;
import android.util.Size;
import android.view.Surface;
import java.nio.ByteBuffer;
import java.util.ArrayDeque;

/** Recibe las fotos de la cámara. */
public class ImageReader implements AutoCloseable {
    public interface OnImageAvailableListener { void onImageAvailable(ImageReader reader); }
    private final int width, height, format, max;
    private final ArrayDeque<Image> ready = new ArrayDeque<>();
    private int out;
    private boolean closed;
    private Surface surface;
    private OnImageAvailableListener listener;
    private Handler handler;

    ImageReader(int width, int height, int format, int max) { this.width = width; this.height = height; this.format = format; this.max = max; }
    public static ImageReader newInstance(int width, int height, int format, int max) {
        if (width < 1 || height < 1) throw new IllegalArgumentException("The image dimensions must be positive");
        if (max < 1) throw new IllegalArgumentException("Maximum outstanding image count must be at least 1");
        return new ImageReader(width, height, format, max);
    }
    public static ImageReader newInstance(int width, int height, int format, int max, long usage) { return newInstance(width, height, format, max); }
    public int getWidth() { return width; }
    public int getHeight() { return height; }
    public int getImageFormat() { return format; }
    public int getHardwareBufferFormat() { return 0x21; }
    public int getDataSpace() { return 0x08c20000; }
    public long getUsage() { return 3; }
    public int getMaxImages() { return max; }
    public synchronized Surface getSurface() { if (surface == null) surface = Bridge.surface(this); return surface; }

    public synchronized Image acquireNextImage() {
        if (ready.isEmpty()) return null;
        if (out >= max) throw new IllegalStateException("maxImages (" + max + ") has already been acquired, call #close before acquiring more.");
        out++;
        return ready.poll();
    }
    public synchronized Image acquireLatestImage() {
        while (ready.size() > 1) ready.poll();
        return acquireNextImage();
    }
    public void setOnImageAvailableListener(OnImageAvailableListener l, Handler h) {
        listener = l;
        handler = h != null || l == null ? h : new Handler(Looper.myLooper());
    }
    public void discardFreeBuffers() {}
    public synchronized void close() { closed = true; ready.clear(); listener = null; }

    /** Oculto: una foto de la cámara. */
    public void push(byte[] jpeg, Size size, long time) {
        OnImageAvailableListener l; Handler h;
        synchronized (this) {
            if (closed) return;
            while (ready.size() >= max) ready.poll();
            ready.add(new Photo(jpeg, size, time));
            l = listener; h = handler;
        }
        if (l != null) h.post(() -> { if (!closed) l.onImageAvailable(this); });
    }

    private final class Photo extends Image {
        private byte[] data; private final Size size; private long time;
        Photo(byte[] data, Size size, long time) { this.data = data; this.size = size; this.time = time; }
        private void open() { if (data == null) throw new IllegalStateException("Image is already closed"); }
        public int getFormat() { open(); return format; }
        public int getWidth() { open(); return size.getWidth(); }
        public int getHeight() { open(); return size.getHeight(); }
        public long getTimestamp() { open(); return time; }
        public void setTimestamp(long t) { time = t; }
        public Plane[] getPlanes() {
            open();
            ByteBuffer b = ByteBuffer.wrap(data);
            return new Plane[] { new Plane() {
                public int getRowStride() { return 0; }
                public int getPixelStride() { return 0; }
                public ByteBuffer getBuffer() { return b; }
            } };
        }
        public void close() { if (data != null) { data = null; synchronized (ImageReader.this) { out--; } } }
    }
}
