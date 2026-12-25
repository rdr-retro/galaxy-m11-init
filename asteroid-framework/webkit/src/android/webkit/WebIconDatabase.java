package android.webkit;

import android.content.ContentResolver;
import android.graphics.Bitmap;

public abstract class WebIconDatabase {
    public interface IconListener { void onReceivedIcon(String url, Bitmap icon); }

    public WebIconDatabase() {}
    public static WebIconDatabase getInstance() { return WebViewFactory.getProvider().getWebIconDatabase(); }
    public abstract void open(String path);
    public abstract void close();
    public abstract void removeAllIcons();
    public abstract void requestIconForPageUrl(String url, IconListener listener);
    public abstract void bulkRequestIconForPageUrl(ContentResolver cr, String where, IconListener listener);
    public abstract void retainIconForPageUrl(String url);
    public abstract void releaseIconForPageUrl(String url);
}
