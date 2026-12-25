package android.media;

/** Calidades de vídeo que da el sensor. */
public class CamcorderProfile {
    public static final int QUALITY_LOW = 0, QUALITY_HIGH = 1, QUALITY_QCIF = 2, QUALITY_CIF = 3, QUALITY_480P = 4, QUALITY_720P = 5, QUALITY_1080P = 6, QUALITY_QVGA = 7, QUALITY_2160P = 8;
    public static final int QUALITY_TIME_LAPSE_LOW = 1000, QUALITY_TIME_LAPSE_HIGH = 1001;
    public int duration = 30, quality, fileFormat = 2, videoCodec = 2, videoBitRate, videoFrameRate = 30, videoFrameWidth, videoFrameHeight, audioCodec = 3, audioBitRate = 128000, audioSampleRate = 48000, audioChannels = 2;
    private CamcorderProfile(int q, int w, int h, int rate) { quality = q; videoFrameWidth = w; videoFrameHeight = h; videoBitRate = rate; }
    public static CamcorderProfile get(int quality) { return get(0, quality); }
    public static CamcorderProfile get(int camera, int quality) {
        switch (quality) {
            case QUALITY_LOW: case QUALITY_480P: return new CamcorderProfile(quality, 640, 480, 2000000);
            case QUALITY_720P: return new CamcorderProfile(quality, 1280, 720, 8000000);
            case QUALITY_HIGH: case QUALITY_1080P: return new CamcorderProfile(quality, 1920, 1080, 14000000);
            default: throw new IllegalArgumentException("Unsupported quality level: " + quality);
        }
    }
    public static boolean hasProfile(int quality) { return hasProfile(0, quality); }
    public static boolean hasProfile(int camera, int quality) {
        return android.hardware.camera2.Bridge.info(String.valueOf(camera)) != null && (quality <= QUALITY_HIGH || quality >= QUALITY_480P && quality <= QUALITY_1080P) && quality >= 0;
    }
}
