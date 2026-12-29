package asteroid.os;

import android.graphics.Bitmap;

/** La de verdad está en crates/vm/src/apkpick.rs. */
public final class Packages {
    /** Dónde se puede mirar: la memoria y, si está puesta, la tarjeta. */
    public static native String[] places();
    /** `f`, tamaño y nombre de cada APK y `d` y nombre de cada carpeta; nulo si no se puede leer. */
    public static native String[] list(String folder);
    /** Paquete, nombre, versión, "1" si ya está instalada y los permisos; nulo si no es una app. */
    public static native String[] read(String apk);
    public static native Bitmap icon(String apk);
    /** El paquete instalado, o `!` y por qué no se ha podido. */
    public static native String install(String apk);
}
