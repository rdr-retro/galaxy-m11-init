package android.hardware.camera2;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.os.Handler;
import java.util.Collections;
import java.util.Set;
import java.util.concurrent.Executor;

public final class CameraManager {
    public abstract static class AvailabilityCallback {
        public AvailabilityCallback() {}
        public void onCameraAvailable(String id) {}
        public void onCameraUnavailable(String id) {}
        public void onCameraRemoved(String id) {}
        public void onCameraAccessPrioritiesChanged() {}
        public void onPhysicalCameraAvailable(String id, String physical) {}
        public void onPhysicalCameraUnavailable(String id, String physical) {}
    }
    public abstract static class TorchCallback {
        public TorchCallback() {}
        public void onTorchModeUnavailable(String id) {}
        public void onTorchModeChanged(String id, boolean on) {}
        public void onTorchStrengthLevelChanged(String id, int level) {}
    }

    private final Context context;
    CameraManager(Context context) { this.context = context; }
    static CameraManager get(Context context) { return new CameraManager(context); }

    public String[] getCameraIdList() throws CameraAccessException { return Bridge.cameras().keySet().toArray(new String[0]); }
    public Set<Set<String>> getConcurrentCameraIds() throws CameraAccessException { return Collections.emptySet(); }
    public CameraCharacteristics getCameraCharacteristics(String id) throws CameraAccessException {
        if (id == null) throw new IllegalArgumentException("cameraId is null");
        CameraCharacteristics c = Bridge.cameras().get(id);
        if (c == null) throw new IllegalArgumentException("supplied cameraId " + id + " is invalid");
        return c;
    }
    public void openCamera(String id, CameraDevice.StateCallback callback, Handler handler) throws CameraAccessException { openCamera(id, CameraDeviceImpl.on(handler), callback); }
    public void openCamera(String id, Executor executor, CameraDevice.StateCallback callback) throws CameraAccessException {
        if (id == null) throw new IllegalArgumentException("cameraId was null");
        if (callback == null) throw new IllegalArgumentException("callback is null");
        if (context.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) throw new SecurityException("camera permission denied");
        Bridge.open(id, executor, callback);
    }
    public void registerAvailabilityCallback(AvailabilityCallback callback, Handler handler) { registerAvailabilityCallback(CameraDeviceImpl.on(handler), callback); }
    public void registerAvailabilityCallback(Executor executor, AvailabilityCallback callback) {
        for (String id : Bridge.cameras().keySet()) executor.execute(() -> callback.onCameraAvailable(id));
    }
    public void unregisterAvailabilityCallback(AvailabilityCallback callback) {}
    // Los sensores del M11 no llevan la linterna por aquí todavía.
    public void registerTorchCallback(TorchCallback callback, Handler handler) { registerTorchCallback(CameraDeviceImpl.on(handler), callback); }
    public void registerTorchCallback(Executor executor, TorchCallback callback) {
        for (String id : Bridge.cameras().keySet()) executor.execute(() -> callback.onTorchModeUnavailable(id));
    }
    public void unregisterTorchCallback(TorchCallback callback) {}
    public void setTorchMode(String id, boolean on) throws CameraAccessException { throw new CameraAccessException(CameraAccessException.CAMERA_ERROR, "torch not available"); }
    public void turnOnTorchWithStrengthLevel(String id, int level) throws CameraAccessException { setTorchMode(id, true); }
    public int getTorchStrengthLevel(String id) throws CameraAccessException { return 1; }
    public boolean isCameraDeviceSetupSupported(String id) throws CameraAccessException { return false; }
}
