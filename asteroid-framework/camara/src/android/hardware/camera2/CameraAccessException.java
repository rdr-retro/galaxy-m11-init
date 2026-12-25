package android.hardware.camera2;

public class CameraAccessException extends android.util.AndroidException {
    public static final int CAMERA_DISABLED = 1, CAMERA_DISCONNECTED = 2, CAMERA_ERROR = 3, CAMERA_IN_USE = 4, MAX_CAMERAS_IN_USE = 5;
    private final int reason;
    public final int getReason() { return reason; }
    public CameraAccessException(int problem) { super(text(problem)); reason = problem; }
    public CameraAccessException(int problem, String message) { super(text(problem) + ": " + message); reason = problem; }
    public CameraAccessException(int problem, String message, Throwable cause) { super(text(problem) + ": " + message, cause); reason = problem; }
    public CameraAccessException(int problem, Throwable cause) { super(text(problem), cause); reason = problem; }
    private static String text(int p) {
        switch (p) {
            case CAMERA_DISABLED: return "CAMERA_DISABLED (1)";
            case CAMERA_DISCONNECTED: return "CAMERA_DISCONNECTED (2)";
            case CAMERA_ERROR: return "CAMERA_ERROR (3)";
            case CAMERA_IN_USE: return "CAMERA_IN_USE (4)";
            default: return "Camera problem (" + p + ")";
        }
    }
}
