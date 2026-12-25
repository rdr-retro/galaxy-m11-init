package android.hardware.camera2.params;

import android.util.Size;
import android.view.Surface;
import java.util.ArrayList;
import java.util.List;

public final class OutputConfiguration {
    public static final int SURFACE_GROUP_ID_NONE = -1;
    private final ArrayList<Surface> surfaces = new ArrayList<>();
    private int group = SURFACE_GROUP_ID_NONE;
    public OutputConfiguration(Surface s) { surfaces.add(s); }
    public OutputConfiguration(int group, Surface s) { this(s); this.group = group; }
    public <T> OutputConfiguration(Size size, Class<T> c) {}
    public void addSurface(Surface s) { surfaces.add(s); }
    public void removeSurface(Surface s) { surfaces.remove(s); }
    public void enableSurfaceSharing() {}
    public int getMaxSharedSurfaceCount() { return 1; }
    public Surface getSurface() { return surfaces.isEmpty() ? null : surfaces.get(0); }
    public List<Surface> getSurfaces() { return new ArrayList<>(surfaces); }
    public int getSurfaceGroupId() { return group; }
    public void setPhysicalCameraId(String id) {}
    public void setStreamUseCase(long v) {}
    public long getStreamUseCase() { return 0; }
    public void setDynamicRangeProfile(long v) {}
    public long getDynamicRangeProfile() { return 1; }
    public void setMirrorMode(int v) {}
    public int getMirrorMode() { return 0; }
    public void setTimestampBase(int v) {}
    public int getTimestampBase() { return 0; }
}
