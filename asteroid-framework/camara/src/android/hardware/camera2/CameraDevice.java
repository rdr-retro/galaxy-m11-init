package android.hardware.camera2;

import android.hardware.camera2.params.InputConfiguration;
import android.hardware.camera2.params.OutputConfiguration;
import android.hardware.camera2.params.SessionConfiguration;
import android.os.Handler;
import android.view.Surface;
import java.util.List;
import java.util.Set;

public abstract class CameraDevice implements AutoCloseable {
    public static final int TEMPLATE_PREVIEW = 1, TEMPLATE_STILL_CAPTURE = 2, TEMPLATE_RECORD = 3, TEMPLATE_VIDEO_SNAPSHOT = 4, TEMPLATE_ZERO_SHUTTER_LAG = 5, TEMPLATE_MANUAL = 6;
    public static final int AUDIO_RESTRICTION_NONE = 0, AUDIO_RESTRICTION_VIBRATION = 1, AUDIO_RESTRICTION_VIBRATION_SOUND = 3;

    public abstract static class StateCallback {
        public static final int ERROR_CAMERA_IN_USE = 1, ERROR_MAX_CAMERAS_IN_USE = 2, ERROR_CAMERA_DISABLED = 3, ERROR_CAMERA_DEVICE = 4, ERROR_CAMERA_SERVICE = 5;
        public StateCallback() {}
        public abstract void onOpened(CameraDevice camera);
        public void onClosed(CameraDevice camera) {}
        public abstract void onDisconnected(CameraDevice camera);
        public abstract void onError(CameraDevice camera, int error);
    }

    CameraDevice() {}
    public abstract String getId();
    public abstract void close();
    public abstract CaptureRequest.Builder createCaptureRequest(int template) throws CameraAccessException;
    public CaptureRequest.Builder createCaptureRequest(int template, Set<String> physical) throws CameraAccessException { return createCaptureRequest(template); }
    public abstract void createCaptureSession(List<Surface> outputs, CameraCaptureSession.StateCallback callback, Handler handler) throws CameraAccessException;
    public abstract void createCaptureSessionByOutputConfigurations(List<OutputConfiguration> outputs, CameraCaptureSession.StateCallback callback, Handler handler) throws CameraAccessException;
    public abstract void createCaptureSession(SessionConfiguration config) throws CameraAccessException;
    public void createReprocessableCaptureSession(InputConfiguration in, List<Surface> outputs, CameraCaptureSession.StateCallback callback, Handler handler) throws CameraAccessException { throw new IllegalArgumentException("reprocessing not supported"); }
    public void createConstrainedHighSpeedCaptureSession(List<Surface> outputs, CameraCaptureSession.StateCallback callback, Handler handler) throws CameraAccessException { throw new UnsupportedOperationException("high speed video not supported"); }
    public CaptureRequest.Builder createReprocessCaptureRequest(TotalCaptureResult in) throws CameraAccessException { throw new IllegalArgumentException("reprocessing not supported"); }
    public boolean isSessionConfigurationSupported(SessionConfiguration config) throws CameraAccessException { throw new UnsupportedOperationException(); }
    public void setCameraAudioRestriction(int mode) throws CameraAccessException {}
    public int getCameraAudioRestriction() throws CameraAccessException { return AUDIO_RESTRICTION_NONE; }
}
