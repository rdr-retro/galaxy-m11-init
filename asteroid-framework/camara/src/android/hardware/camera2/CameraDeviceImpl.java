package android.hardware.camera2;

import android.graphics.ImageFormat;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.params.OutputConfiguration;
import android.hardware.camera2.params.SessionConfiguration;
import android.media.ImageReader;
import android.os.Handler;
import android.os.Looper;
import android.util.Size;
import android.view.Surface;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.concurrent.Executor;

/** Una cámara abierta y su sesión: el motor solo lleva una a la vez. */
final class CameraDeviceImpl extends CameraDevice {
    private static int next = 1;
    private final String id;
    private final CameraCharacteristics info;
    private final Executor executor;
    private final StateCallback callback;
    private boolean closed;
    private Session session;

    CameraDeviceImpl(String id, CameraCharacteristics info, Executor executor, StateCallback callback) {
        this.id = id; this.info = info; this.executor = executor; this.callback = callback;
    }

    static Executor on(Handler h) {
        Looper l = Looper.myLooper();
        Handler to = h != null ? h : new Handler(l != null ? l : Looper.getMainLooper());
        return r -> to.post(r);
    }

    public String getId() { return id; }

    public synchronized void close() {
        if (closed) return;
        closed = true;
        end();
        if (Bridge.active == this) { Bridge.active = null; Bridge.send("cierra"); }
        executor.execute(() -> callback.onClosed(this));
    }

    /** Otra app o el sistema se queda con la cámara. */
    synchronized void lose() {
        if (closed) return;
        end();
        if (Bridge.active == this) { Bridge.active = null; Bridge.send("cierra"); }
        executor.execute(() -> callback.onDisconnected(this));
    }

    private void end() { if (session != null) { session.finish(); session = null; } }

    private void check() throws CameraAccessException {
        if (closed) throw new IllegalStateException("CameraDevice was already closed");
        if (Bridge.active != this) throw new CameraAccessException(CameraAccessException.CAMERA_DISCONNECTED);
    }

    private static boolean has(int[] all, int v) {
        if (all != null) for (int x : all) if (x == v) return true;
        return false;
    }

    public CaptureRequest.Builder createCaptureRequest(int template) throws CameraAccessException {
        check();
        if (template < TEMPLATE_PREVIEW || template > TEMPLATE_MANUAL) throw new IllegalArgumentException("template " + template);
        CaptureRequest.Builder b = new CaptureRequest.Builder();
        boolean video = template == TEMPLATE_RECORD || template == TEMPLATE_VIDEO_SNAPSHOT;
        int[] af = info.get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES);
        int want = video ? CameraMetadata.CONTROL_AF_MODE_CONTINUOUS_VIDEO : CameraMetadata.CONTROL_AF_MODE_CONTINUOUS_PICTURE;
        b.set(CaptureRequest.CONTROL_MODE, CameraMetadata.CONTROL_MODE_AUTO);
        b.set(CaptureRequest.CONTROL_CAPTURE_INTENT, template);
        b.set(CaptureRequest.CONTROL_AE_MODE, CameraMetadata.CONTROL_AE_MODE_ON);
        b.set(CaptureRequest.CONTROL_AE_LOCK, false);
        b.set(CaptureRequest.CONTROL_AE_EXPOSURE_COMPENSATION, 0);
        b.set(CaptureRequest.CONTROL_AF_MODE, has(af, want) ? want : has(af, CameraMetadata.CONTROL_AF_MODE_AUTO) ? CameraMetadata.CONTROL_AF_MODE_AUTO : CameraMetadata.CONTROL_AF_MODE_OFF);
        b.set(CaptureRequest.CONTROL_AWB_MODE, CameraMetadata.CONTROL_AWB_MODE_AUTO);
        b.set(CaptureRequest.CONTROL_AWB_LOCK, false);
        b.set(CaptureRequest.FLASH_MODE, CameraMetadata.FLASH_MODE_OFF);
        b.set(CaptureRequest.SCALER_CROP_REGION, info.get(CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE));
        return b;
    }

    public void createCaptureSession(List<Surface> outputs, CameraCaptureSession.StateCallback cb, Handler handler) throws CameraAccessException { start(outputs, on(handler), cb); }
    public void createCaptureSessionByOutputConfigurations(List<OutputConfiguration> outputs, CameraCaptureSession.StateCallback cb, Handler handler) throws CameraAccessException {
        start(surfaces(outputs), on(handler), cb);
    }
    public void createCaptureSession(SessionConfiguration c) throws CameraAccessException { start(surfaces(c.getOutputConfigurations()), c.getExecutor(), c.getStateCallback()); }
    private static List<Surface> surfaces(List<OutputConfiguration> l) {
        ArrayList<Surface> r = new ArrayList<>();
        for (OutputConfiguration o : l) r.addAll(o.getSurfaces());
        return r;
    }

    private synchronized void start(List<Surface> outputs, Executor on, CameraCaptureSession.StateCallback cb) throws CameraAccessException {
        check();
        Size view = null, photo = null;
        for (Surface s : outputs) {
            Object o = Bridge.source(s);
            if (o instanceof SurfaceTexture) view = ((SurfaceTexture) o).bufferSize();
            else if (o instanceof ImageReader && ((ImageReader) o).getImageFormat() == ImageFormat.JPEG) photo = new Size(((ImageReader) o).getWidth(), ((ImageReader) o).getHeight());
            else throw new IllegalArgumentException("Surface was abandoned or has an unsupported format");
        }
        end();
        Session s = session = new Session(on, cb, outputs);
        android.hardware.camera2.params.StreamConfigurationMap map = info.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
        view = sharp(map.getOutputSizes(SurfaceTexture.class), view != null ? view : new Size(640, 480));
        photo = near(map.getOutputSizes(ImageFormat.JPEG), photo != null ? photo : new Size(640, 480));
        s.photo = photo;
        if (!Bridge.send("abre " + id + " " + view.getWidth() + " " + view.getHeight() + " " + photo.getWidth() + " " + photo.getHeight())) {
            session = null;
            on.execute(() -> cb.onConfigureFailed(s));
        }
    }

    /** Lo que pide la app, pero sin quedarse corto para la pantalla: misma forma y 720 líneas o más. */
    private static Size sharp(Size[] all, Size want) {
        Size best = near(all, want);
        if (best.getHeight() >= 720) return best;
        Size more = null;
        for (Size s : all) {
            boolean same = Math.abs(s.getWidth() * best.getHeight() - s.getHeight() * best.getWidth()) * 100L <= (long) s.getWidth() * best.getHeight();
            if (same && s.getHeight() >= 720 && s.getHeight() <= 1080 && (more == null || s.getHeight() < more.getHeight())) more = s;
        }
        return more != null ? more : best;
    }

    /** El tamaño admitido más parecido, como hace Android con la vista previa. */
    private static Size near(Size[] all, Size want) {
        Size best = null; long least = Long.MAX_VALUE;
        for (Size s : all) {
            long dw = s.getWidth() - want.getWidth(), dh = s.getHeight() - want.getHeight(), d = dw * dw + dh * dh;
            if (d < least) { least = d; best = s; }
        }
        return best != null ? best : want;
    }

    void event(int kind, String text, byte[] data, int token) {
        Session s = session;
        if (kind == Bridge.LOST) { lose(); return; }
        if (s == null) return;
        if (kind == Bridge.OPENED) s.ready();
        else if (kind == Bridge.FRAME) s.frame(text);
        else if (kind == Bridge.PHOTO) s.picture(data, token);
        else if (kind == Bridge.FAILED) {
            if (!s.configured) { session = null; s.on.execute(() -> s.callback.onConfigureFailed(s)); }
            else if (!s.lostPhoto(text)) executor.execute(() -> callback.onError(this, StateCallback.ERROR_CAMERA_DEVICE));
        }
    }

    /** Lo pedido con una llamada. */
    private static final class Job {
        CaptureRequest request; CameraCaptureSession.CaptureCallback callback; Executor on; int sequence; boolean repeating, last, photo, done; long stamp, time; byte[] jpeg;
    }

    private final class Session extends CameraCaptureSession {
        final Executor on; final CameraCaptureSession.StateCallback callback; final List<Surface> outputs;
        final LinkedHashMap<Integer, Job> jobs = new LinkedHashMap<>();
        boolean configured, over; Size photo; int repeating;
        Session(Executor on, CameraCaptureSession.StateCallback callback, List<Surface> outputs) { this.on = on; this.callback = callback; this.outputs = new ArrayList<>(outputs); }

        public CameraDevice getDevice() { return CameraDeviceImpl.this; }

        void ready() {
            if (configured) return;
            configured = true;
            on.execute(() -> { callback.onConfigured(this); callback.onReady(this); });
        }
        void finish() {
            if (over) return;
            over = true;
            synchronized (jobs) { jobs.clear(); }
            on.execute(() -> callback.onClosed(this));
        }
        private void live() throws CameraAccessException {
            if (over) throw new IllegalStateException("Session has been closed; further changes are illegal.");
            check();
        }
        private int add(CaptureRequest r, Executor on, CaptureCallback cb, int sequence, boolean repeating, boolean last) {
            if (r.targets.isEmpty()) throw new IllegalArgumentException("Each request must have at least one Surface target");
            Job j = new Job();
            j.request = r; j.callback = cb; j.on = on; j.sequence = sequence; j.repeating = repeating; j.last = last;
            for (Surface s : r.targets) {
                if (!outputs.contains(s)) throw new IllegalArgumentException("CaptureRequest contains unconfigured Input/Output Surface!");
                if (Bridge.source(s) instanceof ImageReader) j.photo = true;
            }
            int token;
            synchronized (jobs) {
                token = next++;
                if (repeating) { Job old = jobs.remove(this.repeating); if (old != null && old.callback != null) { long f = old.stamp; old.on.execute(() -> old.callback.onCaptureSequenceCompleted(this, old.sequence, f)); } this.repeating = token; }
                jobs.put(token, j);
            }
            Bridge.send((repeating ? "repite " + token : "una " + token + " " + (j.photo ? 1 : 0)) + ";" + r.order());
            return token;
        }
        public int captureBurst(List<CaptureRequest> requests, CaptureCallback cb, Handler h) throws CameraAccessException { return captureBurstRequests(requests, CameraDeviceImpl.on(h), cb); }
        public int captureBurstRequests(List<CaptureRequest> requests, Executor on, CaptureCallback cb) throws CameraAccessException {
            live();
            if (requests.isEmpty()) throw new IllegalArgumentException("Requests must have at least one element");
            int sequence = next++, n = 0;
            for (CaptureRequest r : requests) add(r, on, cb, sequence, false, ++n == requests.size());
            return sequence;
        }
        public int setRepeatingBurst(List<CaptureRequest> requests, CaptureCallback cb, Handler h) throws CameraAccessException { return setSingleRepeatingRequest(requests.get(0), CameraDeviceImpl.on(h), cb); }
        public int setSingleRepeatingRequest(CaptureRequest r, Executor on, CaptureCallback cb) throws CameraAccessException {
            live();
            int sequence = next++;
            add(r, on, cb, sequence, true, true);
            return sequence;
        }
        public void stopRepeating() throws CameraAccessException {
            live();
            Bridge.send("para");
            Job j; synchronized (jobs) { j = jobs.remove(repeating); repeating = 0; }
            if (j != null && j.callback != null) j.on.execute(() -> j.callback.onCaptureSequenceCompleted(this, j.sequence, j.stamp));
            on.execute(() -> callback.onReady(this));
        }
        public void abortCaptures() throws CameraAccessException {
            live();
            Bridge.send("para");
            ArrayList<Job> all; synchronized (jobs) { all = new ArrayList<>(jobs.values()); jobs.clear(); repeating = 0; }
            for (Job j : all) if (j.callback != null) j.on.execute(() -> j.callback.onCaptureSequenceAborted(this, j.sequence));
            on.execute(() -> callback.onReady(this));
        }
        public void close() {
            if (over) return;
            if (session == this) { Bridge.send("para"); session = null; }
            finish();
        }

        /** Primera línea: ficha, número de imagen, si es foto; luego los datos. */
        void frame(String text) {
            int nl = text.indexOf('\n');
            String[] h = text.substring(0, nl).split(" ");
            int token = Integer.parseInt(h[0]); long n = Long.parseLong(h[1]);
            for (Surface s : outputs) { Object o = Bridge.source(s); if (o instanceof SurfaceTexture) ((SurfaceTexture) o).frame(info.get(CameraCharacteristics.SENSOR_ORIENTATION), info.get(CameraCharacteristics.LENS_FACING) == CameraMetadata.LENS_FACING_FRONT); }
            Job j; synchronized (jobs) { j = jobs.get(token); }
            if (j == null) return;
            TotalCaptureResult r = new TotalCaptureResult(new Tabla(text.substring(nl + 1)), j.request, j.sequence, n, id);
            Long shot = r.get(CaptureResult.SENSOR_TIMESTAMP);
            byte[] early;
            synchronized (jobs) {
                j.stamp = n; j.time = shot != null ? shot : System.nanoTime(); j.done = true;
                early = j.jpeg;
                if (!j.repeating && (!j.photo || early != null)) jobs.remove(token);
            }
            if (early != null) deliver(j, early);
            if (j.callback == null) return;
            j.on.execute(() -> {
                j.callback.onCaptureStarted(this, j.request, j.time, n);
                j.callback.onCaptureCompleted(this, j.request, r);
                if (!j.repeating && j.last) j.callback.onCaptureSequenceCompleted(this, j.sequence, n);
            });
        }
        void picture(byte[] jpeg, int token) {
            Job j;
            synchronized (jobs) {
                j = jobs.get(token);
                if (j == null) return;
                // La foto lleva la hora de su fotograma: si sus datos no han llegado, los espera.
                if (!j.done) { j.jpeg = jpeg; return; }
                jobs.remove(token);
            }
            deliver(j, jpeg);
        }
        private void deliver(Job j, byte[] jpeg) {
            for (Surface s : j.request.targets) { Object o = Bridge.source(s); if (o instanceof ImageReader) ((ImageReader) o).push(jpeg, photo, j.time); }
        }
        /** Falla la foto más antigua que siga pendiente. */
        boolean lostPhoto(String why) {
            if (!why.contains("foto")) return false;
            Job j = null; int token = 0;
            synchronized (jobs) {
                for (Integer k : jobs.keySet()) if (jobs.get(k).photo) { token = k; j = jobs.get(k); break; }
                if (j != null) jobs.remove(token);
            }
            if (j == null || j.callback == null) return true;
            Job f = j;
            f.on.execute(() -> {
                if (f.done) for (Surface s : f.request.targets) { if (Bridge.source(s) instanceof ImageReader) f.callback.onCaptureBufferLost(this, f.request, s, f.stamp); }
                else f.callback.onCaptureFailed(this, f.request, new CaptureFailure(f.request, CaptureFailure.REASON_ERROR, f.sequence, f.stamp));
            });
            return true;
        }
    }
}
