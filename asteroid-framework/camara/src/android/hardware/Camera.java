package android.hardware;

import android.graphics.ImageFormat;
import android.graphics.Rect;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.Bridge;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraMetadata;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.CaptureResult;
import android.hardware.camera2.TotalCaptureResult;
import android.hardware.camera2.params.MeteringRectangle;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.os.Handler;
import android.os.Looper;
import android.util.Range;
import android.util.Rational;
import android.view.Surface;
import android.view.SurfaceHolder;
import java.io.IOException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** La API antigua de cámara, hecha con camera2. */
public class Camera {
    public static final String ACTION_NEW_PICTURE = "android.hardware.action.NEW_PICTURE", ACTION_NEW_VIDEO = "android.hardware.action.NEW_VIDEO";
    public static final int CAMERA_ERROR_UNKNOWN = 1, CAMERA_ERROR_EVICTED = 2, CAMERA_ERROR_DISABLED = 3, CAMERA_ERROR_SERVER_DIED = 100;

    public interface PreviewCallback { void onPreviewFrame(byte[] data, Camera camera); }
    public interface AutoFocusCallback { void onAutoFocus(boolean success, Camera camera); }
    public interface AutoFocusMoveCallback { void onAutoFocusMoving(boolean start, Camera camera); }
    public interface ShutterCallback { void onShutter(); }
    public interface PictureCallback { void onPictureTaken(byte[] data, Camera camera); }
    public interface OnZoomChangeListener { void onZoomChange(int value, boolean stopped, Camera camera); }
    public interface FaceDetectionListener { void onFaceDetection(Face[] faces, Camera camera); }
    public interface ErrorCallback { void onError(int error, Camera camera); }

    public static class CameraInfo {
        public static final int CAMERA_FACING_BACK = 0, CAMERA_FACING_FRONT = 1;
        public int facing, orientation;
        public boolean canDisableShutterSound = true;
        public CameraInfo() {}
    }
    public static class Face {
        public Rect rect;
        public int score, id = -1;
        public android.graphics.Point leftEye, rightEye, mouth;
        public Face() {}
    }
    public static class Area {
        public Rect rect;
        public int weight;
        public Area(Rect rect, int weight) { this.rect = rect; this.weight = weight; }
        @Override public boolean equals(Object o) { return o instanceof Area && weight == ((Area) o).weight && (rect == null ? ((Area) o).rect == null : rect.equals(((Area) o).rect)); }
        @Override public int hashCode() { return weight; }
    }
    public class Size {
        public int width, height;
        public Size(int w, int h) { width = w; height = h; }
        @Override public boolean equals(Object o) { return o instanceof Size && width == ((Size) o).width && height == ((Size) o).height; }
        @Override public int hashCode() { return width * 32713 + height; }
    }

    private static CameraCharacteristics info(int id) {
        CameraCharacteristics c = Bridge.info(String.valueOf(id));
        if (c == null) throw new RuntimeException("Unknown camera ID");
        return c;
    }
    public static int getNumberOfCameras() { return Bridge.count(); }
    public static void getCameraInfo(int id, CameraInfo out) {
        CameraCharacteristics c = info(id);
        out.facing = c.get(CameraCharacteristics.LENS_FACING) == CameraMetadata.LENS_FACING_FRONT ? CameraInfo.CAMERA_FACING_FRONT : CameraInfo.CAMERA_FACING_BACK;
        out.orientation = c.get(CameraCharacteristics.SENSOR_ORIENTATION);
    }
    public static Camera open(int id) {
        if (!Bridge.allowed() || Bridge.info(String.valueOf(id)) == null) throw new RuntimeException("Fail to connect to camera service");
        return new Camera(id);
    }
    public static Camera open() {
        CameraInfo i = new CameraInfo();
        for (int n = 0; n < getNumberOfCameras(); n++) { getCameraInfo(n, i); if (i.facing == CameraInfo.CAMERA_FACING_BACK) return open(n); }
        return null;
    }

    private final int id;
    private final CameraCharacteristics info;
    private final Handler handler;
    private Parameters params;
    private Surface target;
    private CameraDevice device;
    private CameraCaptureSession session;
    private ImageReader reader;
    private boolean previewing, released;
    private Runnable waiting;
    private AutoFocusCallback focus;
    private ErrorCallback errors;

    private Camera(int id) {
        this.id = id; info = info(id);
        Looper l = Looper.myLooper();
        handler = new Handler(l != null ? l : Looper.getMainLooper());
        params = new Parameters();
    }

    private void check() { if (released) throw new RuntimeException("Camera is being used after Camera.release() was called"); }

    public Parameters getParameters() { check(); Parameters p = new Parameters(); p.unflatten(params.flatten()); p.focusAreas = params.focusAreas; p.meterAreas = params.meterAreas; return p; }
    public void setParameters(Parameters p) {
        check();
        boolean sizes = !p.get("preview-size").equals(params.get("preview-size")) || !p.get("picture-size").equals(params.get("picture-size"));
        Parameters n = new Parameters(); n.unflatten(p.flatten()); n.focusAreas = p.focusAreas; n.meterAreas = p.meterAreas;
        params = n;
        if (previewing && session != null) { if (sizes) { session.close(); session = null; configure(); } else repeat(); }
    }

    public final void setPreviewTexture(SurfaceTexture t) throws IOException {
        check();
        target = t == null ? null : new Surface(t);
        texture = t;
    }
    private SurfaceTexture texture;
    public final void setPreviewDisplay(SurfaceHolder h) throws IOException { check(); target = null; texture = null; }
    public final void startPreview() {
        check();
        if (previewing) return;
        previewing = true;
        if (device != null) { configure(); return; }
        try {
            Bridge.open(String.valueOf(id), r -> handler.post(r), new CameraDevice.StateCallback() {
                @Override public void onOpened(CameraDevice d) { if (released) { d.close(); return; } device = d; if (previewing) configure(); }
                @Override public void onDisconnected(CameraDevice d) { device = null; session = null; if (errors != null) errors.onError(CAMERA_ERROR_EVICTED, Camera.this); }
                @Override public void onError(CameraDevice d, int e) { if (errors != null) errors.onError(CAMERA_ERROR_SERVER_DIED, Camera.this); }
            });
        } catch (CameraAccessException e) { throw new RuntimeException("startPreview failed", e); }
    }

    private void configure() {
        Size p = params.getPreviewSize(), s = params.getPictureSize();
        if (reader != null) reader.close();
        reader = ImageReader.newInstance(s.width, s.height, ImageFormat.JPEG, 2);
        ArrayList<Surface> out = new ArrayList<>();
        // Sin sitio donde verla, la vista previa se queda dentro: hace falta para enfocar y medir la luz.
        if (target == null) { texture = new SurfaceTexture(0); target = new Surface(texture); }
        texture.setDefaultBufferSize(p.width, p.height);
        out.add(target); out.add(reader.getSurface());
        try {
            device.createCaptureSession(out, new CameraCaptureSession.StateCallback() {
                @Override public void onConfigured(CameraCaptureSession c) {
                    if (released || !previewing) return;
                    session = c; repeat();
                    Runnable w = waiting; waiting = null;
                    if (w != null) w.run();
                }
                @Override public void onConfigureFailed(CameraCaptureSession c) { if (errors != null) errors.onError(CAMERA_ERROR_UNKNOWN, Camera.this); }
            }, handler);
        } catch (CameraAccessException e) { throw new RuntimeException("startPreview failed", e); }
    }

    private CaptureRequest.Builder request(int template) throws CameraAccessException {
        CaptureRequest.Builder b = device.createCaptureRequest(template);
        params.apply(b);
        return b;
    }
    private void repeat() {
        try {
            CaptureRequest.Builder b = request(CameraDevice.TEMPLATE_PREVIEW);
            b.addTarget(target);
            session.setRepeatingRequest(b.build(), new CameraCaptureSession.CaptureCallback() {
                @Override public void onCaptureCompleted(CameraCaptureSession c, CaptureRequest r, TotalCaptureResult t) {
                    AutoFocusCallback f = focus;
                    if (f == null) return;
                    Integer s = t.get(CaptureResult.CONTROL_AF_STATE);
                    boolean good = s != null && s == CaptureResult.CONTROL_AF_STATE_FOCUSED_LOCKED;
                    if (good || s == null || s == CaptureResult.CONTROL_AF_STATE_NOT_FOCUSED_LOCKED || s == CaptureResult.CONTROL_AF_STATE_INACTIVE && params.fixed()) { focus = null; f.onAutoFocus(good || params.fixed(), Camera.this); }
                }
            }, handler);
        } catch (CameraAccessException e) { throw new RuntimeException("setParameters failed", e); }
    }
    public final void stopPreview() {
        if (!previewing) return;
        previewing = false; focus = null; waiting = null;
        if (session != null) { session.close(); session = null; }
    }
    public final void release() {
        if (released) return;
        stopPreview(); released = true;
        if (device != null) { device.close(); device = null; }
        if (reader != null) { reader.close(); reader = null; }
    }
    public final void lock() { check(); }
    public final void unlock() { check(); }
    public final void reconnect() throws IOException { check(); }

    private void trigger(int what) {
        if (session == null) return;
        try {
            CaptureRequest.Builder b = request(CameraDevice.TEMPLATE_PREVIEW);
            b.addTarget(target); b.set(CaptureRequest.CONTROL_AF_TRIGGER, what);
            session.capture(b.build(), null, handler);
        } catch (CameraAccessException e) { throw new RuntimeException("autoFocus failed", e); }
    }
    public final void autoFocus(AutoFocusCallback cb) {
        check();
        if (!previewing) throw new RuntimeException("autoFocus failed");
        if (params.fixed()) { if (cb != null) handler.post(() -> cb.onAutoFocus(true, this)); return; }
        Runnable go = () -> { focus = cb; trigger(CameraMetadata.CONTROL_AF_TRIGGER_START); };
        if (session != null) go.run(); else waiting = go;
    }
    public final void cancelAutoFocus() { check(); focus = null; if (!params.fixed()) trigger(CameraMetadata.CONTROL_AF_TRIGGER_CANCEL); }
    public void setAutoFocusMoveCallback(AutoFocusMoveCallback cb) {}

    public final void takePicture(ShutterCallback shutter, PictureCallback raw, PictureCallback jpeg) { takePicture(shutter, raw, null, jpeg); }
    public final void takePicture(ShutterCallback shutter, PictureCallback raw, PictureCallback view, PictureCallback jpeg) {
        check();
        if (!previewing) throw new RuntimeException("takePicture failed");
        Runnable go = () -> {
            try {
                reader.setOnImageAvailableListener(r -> {
                    byte[] data;
                    try (Image i = r.acquireNextImage()) {
                        if (i == null) return;
                        java.nio.ByteBuffer b = i.getPlanes()[0].getBuffer();
                        data = new byte[b.remaining()]; b.get(data);
                    }
                    // Como en Android: tras la foto la vista previa queda parada.
                    stopPreview();
                    if (raw != null) raw.onPictureTaken(null, this);
                    if (view != null) view.onPictureTaken(null, this);
                    if (jpeg != null) jpeg.onPictureTaken(data, this);
                }, handler);
                CaptureRequest.Builder b = request(CameraDevice.TEMPLATE_STILL_CAPTURE);
                b.addTarget(target); b.addTarget(reader.getSurface());
                session.capture(b.build(), new CameraCaptureSession.CaptureCallback() {
                    @Override public void onCaptureStarted(CameraCaptureSession c, CaptureRequest r, long t, long f) { if (shutter != null) shutter.onShutter(); }
                    @Override public void onCaptureFailed(CameraCaptureSession c, CaptureRequest r, android.hardware.camera2.CaptureFailure f) { if (errors != null) errors.onError(CAMERA_ERROR_UNKNOWN, Camera.this); }
                }, handler);
            } catch (CameraAccessException e) { throw new RuntimeException("takePicture failed", e); }
        };
        if (session != null) go.run(); else waiting = go;
    }

    // Las imágenes de la vista previa se quedan en la GPU: estos avisos no llegan.
    public final void setPreviewCallback(PreviewCallback cb) {}
    public final void setOneShotPreviewCallback(PreviewCallback cb) {}
    public final void setPreviewCallbackWithBuffer(PreviewCallback cb) {}
    public final void addCallbackBuffer(byte[] b) {}
    public final void setDisplayOrientation(int degrees) { if (degrees % 90 != 0 || degrees < 0 || degrees > 270) throw new IllegalArgumentException("invalid orientation " + degrees); }
    public final boolean enableShutterSound(boolean on) { return true; }
    public final void setErrorCallback(ErrorCallback cb) { errors = cb; }
    public final void setZoomChangeListener(OnZoomChangeListener l) { zoom = l; }
    private OnZoomChangeListener zoom;
    public final void startSmoothZoom(int v) { throw new IllegalArgumentException("smooth zoom not supported"); }
    public final void stopSmoothZoom() {}
    public final void setFaceDetectionListener(FaceDetectionListener l) {}
    public final void startFaceDetection() { throw new IllegalArgumentException("face detection not supported"); }
    public final void stopFaceDetection() {}

    public class Parameters {
        public static final String WHITE_BALANCE_AUTO = "auto", WHITE_BALANCE_INCANDESCENT = "incandescent", WHITE_BALANCE_FLUORESCENT = "fluorescent", WHITE_BALANCE_WARM_FLUORESCENT = "warm-fluorescent",
            WHITE_BALANCE_DAYLIGHT = "daylight", WHITE_BALANCE_CLOUDY_DAYLIGHT = "cloudy-daylight", WHITE_BALANCE_TWILIGHT = "twilight", WHITE_BALANCE_SHADE = "shade";
        public static final String FLASH_MODE_OFF = "off", FLASH_MODE_AUTO = "auto", FLASH_MODE_ON = "on", FLASH_MODE_RED_EYE = "red-eye", FLASH_MODE_TORCH = "torch";
        public static final String SCENE_MODE_AUTO = "auto", FOCUS_MODE_AUTO = "auto", FOCUS_MODE_INFINITY = "infinity", FOCUS_MODE_MACRO = "macro", FOCUS_MODE_FIXED = "fixed", FOCUS_MODE_EDOF = "edof",
            FOCUS_MODE_CONTINUOUS_VIDEO = "continuous-video", FOCUS_MODE_CONTINUOUS_PICTURE = "continuous-picture", EFFECT_NONE = "none", ANTIBANDING_AUTO = "auto";
        public static final int FOCUS_DISTANCE_NEAR_INDEX = 0, FOCUS_DISTANCE_OPTIMAL_INDEX = 1, FOCUS_DISTANCE_FAR_INDEX = 2, PREVIEW_FPS_MIN_INDEX = 0, PREVIEW_FPS_MAX_INDEX = 1;
        private final String[] WHITE = { null, "auto", "incandescent", "fluorescent", "warm-fluorescent", "daylight", "cloudy-daylight", "twilight", "shade" };
        private final LinkedHashMap<String, String> map = new LinkedHashMap<>();
        List<Area> focusAreas, meterAreas;

        Parameters() {
            StreamConfigurationMap m = info.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
            android.util.Size p = biggest(m.getOutputSizes(ImageFormat.JPEG), 0, 0), v = biggest(m.getOutputSizes(SurfaceTexture.class), p.getWidth(), p.getHeight());
            set("picture-size", p.getWidth() + "x" + p.getHeight()); set("preview-size", v.getWidth() + "x" + v.getHeight());
            set("preview-format", "yuv420sp"); set("picture-format", "jpeg"); set("jpeg-quality", 95); set("jpeg-thumbnail-width", 320); set("jpeg-thumbnail-height", 240); set("jpeg-thumbnail-quality", 90);
            set("preview-fps-range", "15000,30000"); set("preview-frame-rate", 30); set("flash-mode", flash() ? "off" : null); set("whitebalance", "auto"); set("effect", "none"); set("antibanding", "auto");
            set("focus-mode", getSupportedFocusModes().get(0)); set("exposure-compensation", 0); set("zoom", 0); set("rotation", 0); set("scene-mode", "auto");
        }
        private android.util.Size biggest(android.util.Size[] all, int w, int h) {
            android.util.Size best = null;
            for (android.util.Size s : all) {
                if (w > 0 && Math.abs(s.getWidth() * h - s.getHeight() * w) > w * h / 50) continue;
                if (best == null || (long) s.getWidth() * s.getHeight() > (long) best.getWidth() * best.getHeight()) best = s;
            }
            return best != null ? best : all[0];
        }
        private boolean flash() { return Boolean.TRUE.equals(info.get(CameraCharacteristics.FLASH_INFO_AVAILABLE)); }
        private int[] modes(CameraCharacteristics.Key<int[]> k) { int[] v = info.get(k); return v != null ? v : new int[0]; }
        boolean fixed() { return "fixed".equals(get("focus-mode")) || "infinity".equals(get("focus-mode")); }

        void apply(CaptureRequest.Builder b) {
            b.set(CaptureRequest.JPEG_QUALITY, (byte) getJpegQuality());
            b.set(CaptureRequest.JPEG_ORIENTATION, getInt("rotation"));
            b.set(CaptureRequest.JPEG_THUMBNAIL_SIZE, new android.util.Size(getInt("jpeg-thumbnail-width"), getInt("jpeg-thumbnail-height")));
            b.set(CaptureRequest.CONTROL_AE_EXPOSURE_COMPENSATION, getExposureCompensation());
            b.set(CaptureRequest.CONTROL_AE_LOCK, getAutoExposureLock()); b.set(CaptureRequest.CONTROL_AWB_LOCK, getAutoWhiteBalanceLock());
            for (int i = 1; i < WHITE.length; i++) if (WHITE[i].equals(getWhiteBalance())) b.set(CaptureRequest.CONTROL_AWB_MODE, i);
            String f = getFlashMode();
            if (f != null) {
                b.set(CaptureRequest.CONTROL_AE_MODE, f.equals("auto") ? 2 : f.equals("on") ? 3 : f.equals("red-eye") ? 4 : 1);
                b.set(CaptureRequest.FLASH_MODE, f.equals("torch") ? CameraMetadata.FLASH_MODE_TORCH : CameraMetadata.FLASH_MODE_OFF);
            }
            String a = getFocusMode();
            b.set(CaptureRequest.CONTROL_AF_MODE, a.equals("auto") ? 1 : a.equals("macro") ? 2 : a.equals("continuous-video") ? 3 : a.equals("continuous-picture") ? 4 : 0);
            Rect all = info.get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE);
            float z = getZoomRatios().get(getZoom()) / 100f;
            int w = (int) (all.width() / z), h = (int) (all.height() / z), l = (all.width() - w) / 2, t = (all.height() - h) / 2;
            Rect crop = new Rect(l, t, l + w, t + h);
            b.set(CaptureRequest.SCALER_CROP_REGION, crop);
            if (focusAreas != null) b.set(CaptureRequest.CONTROL_AF_REGIONS, regions(focusAreas, crop));
            if (meterAreas != null) b.set(CaptureRequest.CONTROL_AE_REGIONS, regions(meterAreas, crop));
        }
        /** De -1000..1000 a píxeles del sensor. */
        private MeteringRectangle[] regions(List<Area> l, Rect c) {
            MeteringRectangle[] r = new MeteringRectangle[l.size()];
            for (int i = 0; i < r.length; i++) {
                Area a = l.get(i);
                int x = c.left + (a.rect.left + 1000) * c.width() / 2000, y = c.top + (a.rect.top + 1000) * c.height() / 2000;
                r[i] = new MeteringRectangle(x, y, a.rect.width() * c.width() / 2000, a.rect.height() * c.height() / 2000, a.weight);
            }
            return r;
        }

        public String flatten() {
            StringBuilder b = new StringBuilder();
            for (Map.Entry<String, String> e : map.entrySet()) b.append(b.length() > 0 ? ";" : "").append(e.getKey()).append('=').append(e.getValue());
            return b.toString();
        }
        public void unflatten(String s) {
            map.clear();
            for (String kv : s.split(";")) { int i = kv.indexOf('='); if (i > 0) map.put(kv.substring(0, i), kv.substring(i + 1)); }
        }
        public void set(String k, String v) { if (v == null) map.remove(k); else map.put(k, v); }
        public void set(String k, int v) { map.put(k, Integer.toString(v)); }
        public String get(String k) { return map.get(k); }
        public int getInt(String k) { return Integer.parseInt(map.get(k)); }
        public void remove(String k) { map.remove(k); }

        private List<Size> sizes(android.util.Size[] all) { ArrayList<Size> l = new ArrayList<>(); for (android.util.Size s : all) l.add(new Size(s.getWidth(), s.getHeight())); return l; }
        private Size size(String k) { String v = get(k); int i = v.indexOf('x'); return new Size(Integer.parseInt(v.substring(0, i)), Integer.parseInt(v.substring(i + 1))); }
        private StreamConfigurationMap streams() { return info.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP); }
        public void setPreviewSize(int w, int h) { set("preview-size", w + "x" + h); }
        public Size getPreviewSize() { return size("preview-size"); }
        public List<Size> getSupportedPreviewSizes() { return sizes(streams().getOutputSizes(SurfaceTexture.class)); }
        public List<Size> getSupportedVideoSizes() { return getSupportedPreviewSizes(); }
        public Size getPreferredPreviewSizeForVideo() { return getSupportedPreviewSizes().get(0); }
        public void setPictureSize(int w, int h) { set("picture-size", w + "x" + h); }
        public Size getPictureSize() { return size("picture-size"); }
        public List<Size> getSupportedPictureSizes() { return sizes(streams().getOutputSizes(ImageFormat.JPEG)); }
        public void setJpegThumbnailSize(int w, int h) { set("jpeg-thumbnail-width", w); set("jpeg-thumbnail-height", h); }
        public Size getJpegThumbnailSize() { return new Size(getInt("jpeg-thumbnail-width"), getInt("jpeg-thumbnail-height")); }
        public List<Size> getSupportedJpegThumbnailSizes() { return sizes(info.get(CameraCharacteristics.JPEG_AVAILABLE_THUMBNAIL_SIZES)); }
        public void setJpegThumbnailQuality(int q) { set("jpeg-thumbnail-quality", q); }
        public int getJpegThumbnailQuality() { return getInt("jpeg-thumbnail-quality"); }
        public void setJpegQuality(int q) { set("jpeg-quality", q); }
        public int getJpegQuality() { return getInt("jpeg-quality"); }
        public void setPreviewFrameRate(int f) { set("preview-frame-rate", f); }
        public int getPreviewFrameRate() { return getInt("preview-frame-rate"); }
        public List<Integer> getSupportedPreviewFrameRates() { return List.of(15, 30); }
        public void setPreviewFpsRange(int a, int b) { set("preview-fps-range", a + "," + b); }
        public void getPreviewFpsRange(int[] r) { String[] v = get("preview-fps-range").split(","); r[0] = Integer.parseInt(v[0]); r[1] = Integer.parseInt(v[1]); }
        public List<int[]> getSupportedPreviewFpsRange() {
            ArrayList<int[]> l = new ArrayList<>();
            Range<Integer>[] all = info.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES);
            if (all != null) for (Range<Integer> r : all) l.add(new int[] { r.getLower() * 1000, r.getUpper() * 1000 });
            return l;
        }
        public void setPreviewFormat(int f) {}
        public int getPreviewFormat() { return ImageFormat.NV21; }
        public List<Integer> getSupportedPreviewFormats() { return List.of(ImageFormat.NV21); }
        public void setPictureFormat(int f) {}
        public int getPictureFormat() { return ImageFormat.JPEG; }
        public List<Integer> getSupportedPictureFormats() { return List.of(ImageFormat.JPEG); }
        public void setRotation(int r) { if (r != 0 && r != 90 && r != 180 && r != 270) throw new IllegalArgumentException("Invalid rotation=" + r); set("rotation", r); }
        public void setGpsLatitude(double v) { set("gps-latitude", Double.toString(v)); }
        public void setGpsLongitude(double v) { set("gps-longitude", Double.toString(v)); }
        public void setGpsAltitude(double v) { set("gps-altitude", Double.toString(v)); }
        public void setGpsTimestamp(long v) { set("gps-timestamp", Long.toString(v)); }
        public void setGpsProcessingMethod(String v) { set("gps-processing-method", v); }
        public void removeGpsData() { for (String k : new String[] { "latitude", "longitude", "altitude", "timestamp", "processing-method" }) remove("gps-" + k); }
        public String getWhiteBalance() { return get("whitebalance"); }
        public void setWhiteBalance(String v) { set("whitebalance", v); }
        public List<String> getSupportedWhiteBalance() { ArrayList<String> l = new ArrayList<>(); for (int m : modes(CameraCharacteristics.CONTROL_AWB_AVAILABLE_MODES)) if (m > 0 && m < WHITE.length) l.add(WHITE[m]); return l; }
        public String getColorEffect() { return get("effect"); }
        public void setColorEffect(String v) { set("effect", v); }
        public List<String> getSupportedColorEffects() { return List.of("none"); }
        public String getAntibanding() { return get("antibanding"); }
        public void setAntibanding(String v) { set("antibanding", v); }
        public List<String> getSupportedAntibanding() { return List.of("auto"); }
        public String getSceneMode() { return get("scene-mode"); }
        public void setSceneMode(String v) { set("scene-mode", v); }
        public List<String> getSupportedSceneModes() { return List.of("auto"); }
        public String getFlashMode() { return get("flash-mode"); }
        public void setFlashMode(String v) { if (flash()) set("flash-mode", v); }
        public List<String> getSupportedFlashModes() { return flash() ? List.of("off", "auto", "on", "torch") : null; }
        public String getFocusMode() { return get("focus-mode"); }
        public void setFocusMode(String v) { set("focus-mode", v); }
        public List<String> getSupportedFocusModes() {
            ArrayList<String> l = new ArrayList<>();
            for (int m : modes(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES)) { if (m == 1) l.add("auto"); else if (m == 2) l.add("macro"); else if (m == 3) l.add("continuous-video"); else if (m == 4) l.add("continuous-picture"); }
            if (l.isEmpty()) l.add("fixed"); else l.add("infinity");
            return l;
        }
        public float getFocalLength() { return info.get(CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS)[0]; }
        private float angle(float side) { return (float) Math.toDegrees(2 * Math.atan(side / (2 * getFocalLength()))); }
        public float getHorizontalViewAngle() { return angle(info.get(CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE).getWidth()); }
        public float getVerticalViewAngle() { return angle(info.get(CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE).getHeight()); }
        public int getExposureCompensation() { return getInt("exposure-compensation"); }
        public void setExposureCompensation(int v) { set("exposure-compensation", v); }
        public int getMaxExposureCompensation() { Range<Integer> r = info.get(CameraCharacteristics.CONTROL_AE_COMPENSATION_RANGE); return r != null ? r.getUpper() : 0; }
        public int getMinExposureCompensation() { Range<Integer> r = info.get(CameraCharacteristics.CONTROL_AE_COMPENSATION_RANGE); return r != null ? r.getLower() : 0; }
        public float getExposureCompensationStep() { Rational r = info.get(CameraCharacteristics.CONTROL_AE_COMPENSATION_STEP); return r != null ? r.floatValue() : 0; }
        public void setAutoExposureLock(boolean v) { set("auto-exposure-lock", v ? "true" : "false"); }
        public boolean getAutoExposureLock() { return "true".equals(get("auto-exposure-lock")); }
        public boolean isAutoExposureLockSupported() { return true; }
        public void setAutoWhiteBalanceLock(boolean v) { set("auto-whitebalance-lock", v ? "true" : "false"); }
        public boolean getAutoWhiteBalanceLock() { return "true".equals(get("auto-whitebalance-lock")); }
        public boolean isAutoWhiteBalanceLockSupported() { return true; }
        public int getZoom() { return getInt("zoom"); }
        public void setZoom(int v) { set("zoom", v); }
        public boolean isZoomSupported() { return getMaxZoom() > 0; }
        public boolean isSmoothZoomSupported() { return false; }
        public int getMaxZoom() { return getZoomRatios().size() - 1; }
        public List<Integer> getZoomRatios() {
            Float m = info.get(CameraCharacteristics.SCALER_AVAILABLE_MAX_DIGITAL_ZOOM);
            ArrayList<Integer> l = new ArrayList<>();
            for (int z = 100; z <= (m != null ? m * 100 : 100); z += 10) l.add(z);
            return l;
        }
        public void getFocusDistances(float[] r) { r[0] = 0.1f; r[1] = 1.2f; r[2] = Float.POSITIVE_INFINITY; }
        public int getMaxNumFocusAreas() { Integer n = info.get(CameraCharacteristics.CONTROL_MAX_REGIONS_AF); return n != null ? n : 0; }
        public int getMaxNumMeteringAreas() { Integer n = info.get(CameraCharacteristics.CONTROL_MAX_REGIONS_AE); return n != null ? n : 0; }
        public List<Area> getFocusAreas() { return focusAreas; }
        public void setFocusAreas(List<Area> l) { focusAreas = l; }
        public List<Area> getMeteringAreas() { return meterAreas; }
        public void setMeteringAreas(List<Area> l) { meterAreas = l; }
        public int getMaxNumDetectedFaces() { return 0; }
        public void setRecordingHint(boolean v) {}
        public boolean isVideoSnapshotSupported() { return false; }
        public void setVideoStabilization(boolean v) {}
        public boolean getVideoStabilization() { return false; }
        public boolean isVideoStabilizationSupported() { return false; }
    }
}
