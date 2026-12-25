package android.media;

import android.graphics.Rect;
import java.nio.ByteBuffer;

public abstract class Image implements AutoCloseable {
    public abstract static class Plane {
        Plane() {}
        public abstract int getRowStride();
        public abstract int getPixelStride();
        public abstract ByteBuffer getBuffer();
    }
    private Rect crop;
    Image() {}
    public abstract int getFormat();
    public abstract int getWidth();
    public abstract int getHeight();
    public abstract long getTimestamp();
    public void setTimestamp(long t) {}
    public Rect getCropRect() { return crop == null ? new Rect(0, 0, getWidth(), getHeight()) : new Rect(crop); }
    public void setCropRect(Rect r) { crop = r == null ? null : new Rect(r); }
    public int getDataSpace() { return 0x08c20000; }
    public void setDataSpace(int v) {}
    public android.hardware.HardwareBuffer getHardwareBuffer() { return null; }
    public abstract Plane[] getPlanes();
    public abstract void close();
}
