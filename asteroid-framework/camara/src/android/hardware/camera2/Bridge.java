package android.hardware.camera2;

import android.hardware.camera2.params.StreamConfigurationMap;
import android.util.Size;
import android.view.Surface;
import android.view.View;
import java.util.ArrayList;
import java.util.LinkedHashMap;

/** El paso entre camera2 y el motor de cámara. */
public final class Bridge {
    static final int OPENED = 2, FRAME = 3, PHOTO = 4, FAILED = 5, CLOSED = 6, LOST = 7;
    private static LinkedHashMap<String, CameraCharacteristics> cameras;
    static CameraDeviceImpl active;
    private Bridge() {}

    // Implementados por ASTEROID en Rust.
    /** Las cámaras y sus características; vacío si no hay ninguna. */
    static native String list();
    /** Una orden para el motor. Falso si no hay motor. */
    static native boolean send(String order);
    public static native boolean allowed();
    /** Lo que hay detrás de una Surface: SurfaceTexture o ImageReader. */
    public static native Object source(Surface s);
    public static native Surface surface(Object source);
    /** Enseña la cámara en `v`; `m` va de la vista a la imagen, de 0 a 1. */
    public static native void show(View v, float[] m);

    static synchronized LinkedHashMap<String, CameraCharacteristics> cameras() {
        if (cameras != null) return cameras;
        LinkedHashMap<String, CameraCharacteristics> r = new LinkedHashMap<>();
        String all = list();
        if (all == null || all.isEmpty()) return r;
        for (String one : all.split("camara ")) {
            if (one.isEmpty()) continue;
            int nl = one.indexOf('\n');
            r.put(one.substring(0, one.indexOf(' ')), new CameraCharacteristics(new Tabla(one.substring(nl + 1))));
        }
        return cameras = r;
    }

    public static int count() { return cameras().size(); }
    public static CameraCharacteristics info(String id) { return cameras().get(id); }
    public static void open(String id, java.util.concurrent.Executor executor, CameraDevice.StateCallback callback) throws CameraAccessException {
        CameraCharacteristics c = info(id);
        if (c == null) throw new IllegalArgumentException("supplied cameraId " + id + " is invalid");
        if (!allowed()) throw new SecurityException("validateClientPermissionsLocked: Caller does not have permission to open camera \"" + id + "\" without camera permission");
        CameraDeviceImpl before = active;
        if (before != null) before.lose();
        CameraDeviceImpl d = active = new CameraDeviceImpl(id, c, executor, callback);
        executor.execute(() -> callback.onOpened(d));
    }

    /** Formato, ancho, alto y entrada/salida, de cuatro en cuatro. */
    static StreamConfigurationMap map(Tabla t) {
        int[] n = t.ints(0xd000a);
        ArrayList<Size> photo = new ArrayList<>(), view = new ArrayList<>();
        for (int i = 0; i + 3 < n.length; i += 4) {
            if (n[i + 3] != 0) continue;
            if (n[i] == 0x21) photo.add(new Size(n[i + 1], n[i + 2]));
            // La vista previa no pasa de la que admite la GPU con soltura.
            else if (n[i] == 0x22 && n[i + 1] <= 1920 && n[i + 2] <= 1440) view.add(new Size(n[i + 1], n[i + 2]));
        }
        return StreamConfigurationMap.of(photo.toArray(new Size[0]), view.toArray(new Size[0]));
    }

    /** Lo llama ASTEROID en el hilo principal. */
    static void event(int kind, String text, byte[] data, int id) {
        CameraDeviceImpl d = active;
        if (d != null) d.event(kind, text, data, id);
    }
}
