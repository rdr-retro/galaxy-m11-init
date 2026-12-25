package android.hardware.camera2.params;

import android.graphics.ImageFormat;
import android.graphics.SurfaceTexture;
import android.media.ImageReader;
import android.util.Range;
import android.util.Size;
import android.view.Surface;

/** Formatos y tamaños: JPEG para las fotos y vista previa en pantalla. */
public final class StreamConfigurationMap {
    private final Size[] photo, view;
    private StreamConfigurationMap(Size[] photo, Size[] view) { this.photo = photo; this.view = view; }
    public static StreamConfigurationMap of(Size[] photo, Size[] view) { return new StreamConfigurationMap(photo, view); }

    public int[] getOutputFormats() { return new int[] { ImageFormat.JPEG, ImageFormat.PRIVATE }; }
    public int[] getValidOutputFormatsForInput(int format) { return new int[0]; }
    public int[] getInputFormats() { return new int[0]; }
    public Size[] getInputSizes(int format) { return null; }
    public boolean isOutputSupportedFor(int format) { return format == ImageFormat.JPEG || format == ImageFormat.PRIVATE; }
    public static <T> boolean isOutputSupportedFor(Class<T> c) { return c == SurfaceTexture.class || c == ImageReader.class; }
    public boolean isOutputSupportedFor(Surface s) { return s.isValid(); }
    public <T> Size[] getOutputSizes(Class<T> c) { return isOutputSupportedFor(c) && c != ImageReader.class ? view.clone() : null; }
    public Size[] getOutputSizes(int format) { return format == ImageFormat.JPEG ? photo.clone() : format == ImageFormat.PRIVATE ? view.clone() : null; }
    public Size[] getHighResolutionOutputSizes(int format) { return new Size[0]; }
    public Range<Integer>[] getHighSpeedVideoFpsRanges() { return ranges(); }
    public Range<Integer>[] getHighSpeedVideoFpsRangesFor(Size s) { return ranges(); }
    @SuppressWarnings("unchecked") private static Range<Integer>[] ranges() { return (Range<Integer>[]) new Range[0]; }
    public Size[] getHighSpeedVideoSizes() { return new Size[0]; }
    public Size[] getHighSpeedVideoSizesFor(Range<Integer> r) { return new Size[0]; }
    public long getOutputMinFrameDuration(int format, Size s) { return 33333333L; }
    public <T> long getOutputMinFrameDuration(Class<T> c, Size s) { return 33333333L; }
    public long getOutputStallDuration(int format, Size s) { return format == ImageFormat.JPEG ? 300000000L : 0; }
    public <T> long getOutputStallDuration(Class<T> c, Size s) { return 0; }
    @Override public String toString() { return "StreamConfiguration(JPEG: " + photo.length + ", PRIVATE: " + view.length + ")"; }
}
