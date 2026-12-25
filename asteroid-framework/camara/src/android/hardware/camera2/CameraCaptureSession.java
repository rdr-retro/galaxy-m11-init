package android.hardware.camera2;

import android.hardware.camera2.params.OutputConfiguration;
import android.os.Handler;
import android.view.Surface;
import java.util.List;
import java.util.concurrent.Executor;

public abstract class CameraCaptureSession implements AutoCloseable {
    public abstract static class StateCallback {
        public StateCallback() {}
        public abstract void onConfigured(CameraCaptureSession session);
        public abstract void onConfigureFailed(CameraCaptureSession session);
        public void onReady(CameraCaptureSession session) {}
        public void onActive(CameraCaptureSession session) {}
        public void onCaptureQueueEmpty(CameraCaptureSession session) {}
        public void onClosed(CameraCaptureSession session) {}
        public void onSurfacePrepared(CameraCaptureSession session, Surface surface) {}
    }
    public abstract static class CaptureCallback {
        public CaptureCallback() {}
        public void onCaptureStarted(CameraCaptureSession session, CaptureRequest request, long timestamp, long frame) {}
        public void onReadoutStarted(CameraCaptureSession session, CaptureRequest request, long timestamp, long frame) {}
        public void onCaptureProgressed(CameraCaptureSession session, CaptureRequest request, CaptureResult partial) {}
        public void onCaptureCompleted(CameraCaptureSession session, CaptureRequest request, TotalCaptureResult result) {}
        public void onCaptureFailed(CameraCaptureSession session, CaptureRequest request, CaptureFailure failure) {}
        public void onCaptureSequenceCompleted(CameraCaptureSession session, int sequence, long frame) {}
        public void onCaptureSequenceAborted(CameraCaptureSession session, int sequence) {}
        public void onCaptureBufferLost(CameraCaptureSession session, CaptureRequest request, Surface target, long frame) {}
    }

    public CameraCaptureSession() {}
    public abstract CameraDevice getDevice();
    public abstract int captureBurst(List<CaptureRequest> requests, CaptureCallback callback, Handler handler) throws CameraAccessException;
    public abstract int captureBurstRequests(List<CaptureRequest> requests, Executor executor, CaptureCallback callback) throws CameraAccessException;
    public abstract int setRepeatingBurst(List<CaptureRequest> requests, CaptureCallback callback, Handler handler) throws CameraAccessException;
    public abstract int setSingleRepeatingRequest(CaptureRequest request, Executor executor, CaptureCallback callback) throws CameraAccessException;
    public abstract void stopRepeating() throws CameraAccessException;
    public abstract void abortCaptures() throws CameraAccessException;
    public abstract void close();
    public int capture(CaptureRequest request, CaptureCallback callback, Handler handler) throws CameraAccessException { return captureBurst(List.of(request), callback, handler); }
    public int captureSingleRequest(CaptureRequest request, Executor executor, CaptureCallback callback) throws CameraAccessException { return captureBurstRequests(List.of(request), executor, callback); }
    public int setRepeatingRequest(CaptureRequest request, CaptureCallback callback, Handler handler) throws CameraAccessException { return setRepeatingBurst(List.of(request), callback, handler); }
    public int setRepeatingBurstRequests(List<CaptureRequest> requests, Executor executor, CaptureCallback callback) throws CameraAccessException { return setSingleRepeatingRequest(requests.get(0), executor, callback); }
    public boolean isReprocessable() { return false; }
    public Surface getInputSurface() { return null; }
    public void prepare(Surface surface) throws CameraAccessException {}
    public void finalizeOutputConfigurations(List<OutputConfiguration> outputs) throws CameraAccessException {}
    public void updateOutputConfiguration(OutputConfiguration output) throws CameraAccessException { throw new UnsupportedOperationException(); }
    public boolean supportsOfflineProcessing(Surface surface) { return false; }
}
