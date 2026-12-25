package android.hardware.camera2;

public class CaptureFailure {
    public static final int REASON_ERROR = 0, REASON_FLUSHED = 1;
    private final CaptureRequest request;
    private final int reason, sequence;
    private final long frame;
    CaptureFailure(CaptureRequest request, int reason, int sequence, long frame) { this.request = request; this.reason = reason; this.sequence = sequence; this.frame = frame; }
    public CaptureRequest getRequest() { return request; }
    public long getFrameNumber() { return frame; }
    public int getReason() { return reason; }
    public boolean wasImageCaptured() { return false; }
    public int getSequenceId() { return sequence; }
    public String getPhysicalCameraId() { return null; }
}
