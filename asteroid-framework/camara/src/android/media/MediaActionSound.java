package android.media;

/** El clic de la cámara. ASTEROID aún no reproduce sonido en el móvil. */
public class MediaActionSound {
    public static final int SHUTTER_CLICK = 0, FOCUS_COMPLETE = 1, START_VIDEO_RECORDING = 2, STOP_VIDEO_RECORDING = 3;
    public MediaActionSound() {}
    public static boolean mustPlayShutterSound() { return false; }
    private static void check(int s) { if (s < SHUTTER_CLICK || s > STOP_VIDEO_RECORDING) throw new RuntimeException("Unknown sound requested: " + s); }
    public void load(int s) { check(s); }
    public void play(int s) { check(s); }
    public void release() {}
}
