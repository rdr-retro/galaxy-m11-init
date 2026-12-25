package android.webkit;

import android.app.Application;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.graphics.Canvas;
import android.util.AndroidRuntimeException;
import android.util.Log;

/** Arranca el motor web instalado, la primera vez que una app lo necesita. */
public final class WebViewFactory {
    public static class MissingWebViewPackageException extends Exception {
        public MissingWebViewPackageException(String message) { super(message); }
        public MissingWebViewPackageException(Exception e) { super(e); }
    }

    public static class StartupTimestamps {
        long start, end;
        public long getWebViewLoadStart() { return start; }
        public long getCreateContextStart() { return start; }
        public long getCreateContextEnd() { return start; }
        public long getAddAssetsStart() { return start; }
        public long getAddAssetsEnd() { return start; }
        public long getGetClassLoaderStart() { return start; }
        public long getGetClassLoaderEnd() { return start; }
        public long getNativeLoadStart() { return start; }
        public long getNativeLoadEnd() { return start; }
        public long getProviderClassForNameStart() { return start; }
        public long getProviderClassForNameEnd() { return end; }
    }

    public static final int LIBLOAD_SUCCESS = 0;

    static final StartupTimestamps TIMES = new StartupTimestamps();
    private static final Object LOCK = new Object();
    private static WebViewFactoryProvider provider;
    static String dataSuffix;

    private WebViewFactory() {}

    // Implementados por ASTEROID en Rust.
    /** El paquete del motor web, o null si no hay ninguno instalado. */
    static native String enginePackage();
    /** La clase con la que arranca el motor. */
    static native Class<?> engineClass(String name);
    /** Identificador con el que se ven sus recursos desde las apps. */
    static native int resourceId();
    static native Application application();
    static native String errorText(int code);
    static native void drawFunctor(Canvas canvas, int functor);

    static WebViewFactoryProvider getProvider() {
        synchronized (LOCK) {
            if (provider != null) return provider;
            if (enginePackage() == null) {
                throw new AndroidRuntimeException(new MissingWebViewPackageException("No WebView installed"));
            }
            TIMES.start = android.os.SystemClock.uptimeMillis();
            try {
                Class<?> c = engineClass("com.android.webview.chromium.WebViewChromiumFactoryProviderForT");
                TIMES.end = android.os.SystemClock.uptimeMillis();
                provider = (WebViewFactoryProvider) c.getMethod("create", WebViewDelegate.class).invoke(null, new WebViewDelegate());
            } catch (Exception e) {
                Log.e("WebViewFactory", "error instantiating provider", e);
                throw new AndroidRuntimeException(e);
            }
            return provider;
        }
    }

    public static PackageInfo getLoadedPackageInfo() {
        String name = enginePackage();
        if (name == null) return null;
        try {
            return application().getPackageManager()
                    .getPackageInfo(name, PackageManager.GET_META_DATA | PackageManager.GET_SIGNATURES);
        } catch (PackageManager.NameNotFoundException e) {
            return null;
        }
    }

    public static int loadWebViewNativeLibraryFromPackage(String packageName, ClassLoader loader) { return LIBLOAD_SUCCESS; }
}
