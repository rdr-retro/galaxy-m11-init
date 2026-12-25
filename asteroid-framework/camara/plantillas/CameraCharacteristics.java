package android.hardware.camera2;

import android.hardware.camera2.params.StreamConfigurationMap;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/** Lo que sabe hacer una cámara. Las claves las pone genera.py. */
public final class CameraCharacteristics extends CameraMetadata<CameraCharacteristics.Key<?>> {
    public static final class Key<T> extends Dato {
        Key(String name, int tag, char kind, int type) { super(name, tag, kind, type); }
        public Key(String name, Class<T> type) { super(name, 0, '-', 0); }
        public String getName() { return name; }
    }

    private final Tabla table;
    private StreamConfigurationMap map;
    CameraCharacteristics(Tabla table) { this.table = table; }

    @SuppressWarnings("unchecked")
    public <T> T get(Key<T> key) {
        // Se ofrece lo básico de camera2: foto y vista previa.
        if (key == INFO_SUPPORTED_HARDWARE_LEVEL) return (T) Integer.valueOf(INFO_SUPPORTED_HARDWARE_LEVEL_LEGACY);
        if (key == REQUEST_AVAILABLE_CAPABILITIES) return (T) new int[] { REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE };
        if (key == SCALER_STREAM_CONFIGURATION_MAP) {
            if (map == null) map = Bridge.map(table);
            return (T) map;
        }
        T v = (T) table.get(key);
        // Toda cámara da estos datos: sin ellos, es que no lo sabe hacer.
        if (v == null && key == STATISTICS_INFO_AVAILABLE_FACE_DETECT_MODES) return (T) new int[] { 0 };
        if (v == null && key == STATISTICS_INFO_MAX_FACE_COUNT) return (T) Integer.valueOf(0);
        return v;
    }
    public List<Key<?>> getKeys() {
        ArrayList<Key<?>> l = new ArrayList<>();
        for (Dato d : Dato.of(CameraCharacteristics.class)) if (get((Key<?>) d) != null) l.add((Key<?>) d);
        return l;
    }
    public List<CaptureRequest.Key<?>> getAvailableCaptureRequestKeys() {
        ArrayList<CaptureRequest.Key<?>> l = new ArrayList<>();
        for (int t : table.ints(0xc000d)) for (Dato d : Dato.of(CaptureRequest.class)) if (d.tag == t && t != 0) l.add((CaptureRequest.Key<?>) d);
        return l;
    }
    public List<CaptureResult.Key<?>> getAvailableCaptureResultKeys() {
        ArrayList<CaptureResult.Key<?>> l = new ArrayList<>();
        for (int t : table.ints(0xc000e)) for (Dato d : Dato.of(CaptureResult.class)) if (d.tag == t && t != 0) l.add((CaptureResult.Key<?>) d);
        return l;
    }
    public List<CaptureRequest.Key<?>> getAvailableSessionKeys() { return Collections.emptyList(); }
    public List<Key<?>> getAvailableSessionCharacteristicsKeys() { return Collections.emptyList(); }
    public List<Key<?>> getKeysNeedingPermission() { return Collections.emptyList(); }
    public java.util.Set<String> getPhysicalCameraIds() { return Collections.emptySet(); }

    // CLAVES
}
