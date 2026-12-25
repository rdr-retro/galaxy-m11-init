package android.webkit;

import android.content.Context;

/** Obsoleto desde Android 5: las cookies se guardan solas. */
public final class CookieSyncManager {
    private static final CookieSyncManager THE = new CookieSyncManager();

    private CookieSyncManager() {}
    public static CookieSyncManager getInstance() { return THE; }
    public static CookieSyncManager createInstance(Context context) { return THE; }
    public void sync() { CookieManager.getInstance().flush(); }
    public void resetSync() {}
    public void startSync() {}
    public void stopSync() {}
}
