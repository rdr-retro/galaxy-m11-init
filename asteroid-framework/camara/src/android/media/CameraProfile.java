package android.media;

public class CameraProfile {
    public static final int QUALITY_LOW = 0, QUALITY_MEDIUM = 1, QUALITY_HIGH = 2;
    private static final int[] JPEG = { 70, 85, 95 };
    public CameraProfile() {}
    public static int getJpegEncodingQualityParameter(int quality) { return getJpegEncodingQualityParameter(0, quality); }
    public static int getJpegEncodingQualityParameter(int camera, int quality) {
        if (quality < QUALITY_LOW || quality > QUALITY_HIGH) throw new IllegalArgumentException("Unsupported quality level: " + quality);
        return JPEG[quality];
    }
}
