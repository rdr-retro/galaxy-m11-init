package android.hardware.camera2;

import java.util.ArrayList;
import java.util.List;

/** Lo que hizo la cámara en una imagen. Las claves las pone genera.py. */
public class CaptureResult extends CameraMetadata<CaptureResult.Key<?>> {
    public static final class Key<T> extends Dato {
        Key(String name, int tag, char kind, int type) { super(name, tag, kind, type); }
        public Key(String name, Class<T> type) { super(name, 0, '-', 0); }
        public String getName() { return name; }
    }

    private final Tabla table;
    private final CaptureRequest request;
    private final int sequence;
    private final long frame;
    private final String camera;
    CaptureResult(Tabla table, CaptureRequest request, int sequence, long frame, String camera) {
        this.table = table; this.request = request; this.sequence = sequence; this.frame = frame; this.camera = camera;
    }
    @SuppressWarnings("unchecked")
    public <T> T get(Key<T> key) {
        Object v = table.get(key);
        if (v == null) for (CaptureRequest.Key<?> k : request.values.keySet()) if (k.tag != 0 && k.tag == key.tag) return (T) request.values.get(k);
        return (T) v;
    }
    public List<Key<?>> getKeys() {
        ArrayList<Key<?>> l = new ArrayList<>();
        for (Dato d : Dato.of(CaptureResult.class)) if (get((Key<?>) d) != null) l.add((Key<?>) d);
        return l;
    }
    public CaptureRequest getRequest() { return request; }
    public int getSequenceId() { return sequence; }
    public long getFrameNumber() { return frame; }
    public String getCameraId() { return camera; }

    // CLAVES
}
