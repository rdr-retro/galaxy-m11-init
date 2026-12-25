package android.hardware.camera2.params;

import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CaptureRequest;
import java.util.List;
import java.util.concurrent.Executor;

public final class SessionConfiguration {
    public static final int SESSION_REGULAR = 0, SESSION_HIGH_SPEED = 1;
    private final int type;
    private final List<OutputConfiguration> outputs;
    private Executor executor;
    private CameraCaptureSession.StateCallback callback;
    private CaptureRequest params;
    public SessionConfiguration(int type, List<OutputConfiguration> outputs) { this.type = type; this.outputs = outputs; }
    public SessionConfiguration(int type, List<OutputConfiguration> outputs, Executor executor, CameraCaptureSession.StateCallback callback) { this(type, outputs); this.executor = executor; this.callback = callback; }
    public int getSessionType() { return type; }
    public List<OutputConfiguration> getOutputConfigurations() { return outputs; }
    public CameraCaptureSession.StateCallback getStateCallback() { return callback; }
    public Executor getExecutor() { return executor; }
    public void setStateCallback(Executor e, CameraCaptureSession.StateCallback c) { executor = e; callback = c; }
    public void setSessionParameters(CaptureRequest r) { params = r; }
    public CaptureRequest getSessionParameters() { return params; }
}
