package android.hardware.camera2;

import android.view.Surface;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Ajustes de una captura. Las claves las pone genera.py. */
public final class CaptureRequest extends CameraMetadata<CaptureRequest.Key<?>> implements android.os.Parcelable {
    public static final class Key<T> extends Dato {
        Key(String name, int tag, char kind, int type) { super(name, tag, kind, type); }
        public Key(String name, Class<T> type) { super(name, 0, '-', 0); }
        public String getName() { return name; }
    }

    final LinkedHashMap<Key<?>, Object> values;
    final ArrayList<Surface> targets;
    private final Object tag;
    CaptureRequest(Map<Key<?>, Object> values, List<Surface> targets, Object tag) {
        this.values = new LinkedHashMap<>(values);
        this.targets = new ArrayList<>(targets);
        this.tag = tag;
    }
    @SuppressWarnings("unchecked")
    public <T> T get(Key<T> key) { return (T) values.get(key); }
    public List<Key<?>> getKeys() { return new ArrayList<>(values.keySet()); }
    public Object getTag() { return tag; }
    public boolean isReprocess() { return false; }
    public int describeContents() { return 0; }
    public void writeToParcel(android.os.Parcel p, int flags) { throw new UnsupportedOperationException(); }

    /** Como lo entiende el motor de cámara. */
    String order() {
        StringBuilder b = new StringBuilder();
        for (Map.Entry<Key<?>, Object> e : values.entrySet()) Tabla.put(b, e.getKey(), e.getValue());
        return b.toString();
    }

    public static final class Builder {
        private final LinkedHashMap<Key<?>, Object> values = new LinkedHashMap<>();
        private final ArrayList<Surface> targets = new ArrayList<>();
        private Object tag;
        Builder() {}
        public void addTarget(Surface s) { if (!targets.contains(s)) targets.add(s); }
        public void removeTarget(Surface s) { targets.remove(s); }
        public <T> void set(Key<T> key, T value) { if (value == null) values.remove(key); else values.put(key, value); }
        @SuppressWarnings("unchecked")
        public <T> T get(Key<T> key) { return (T) values.get(key); }
        public void setTag(Object t) { tag = t; }
        public CaptureRequest build() { return new CaptureRequest(values, targets, tag); }
    }

    // CLAVES
}
