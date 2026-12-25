package android.webkit;

import android.app.Application;
import android.content.Context;
import android.content.res.Resources;
import android.graphics.Canvas;

/** Lo que el sistema ofrece al motor web. */
public final class WebViewDelegate {
    WebViewDelegate() {}

    public boolean isTraceTagEnabled() { return false; }
    /** Las páginas se pintan en el proceso de la app. */
    public boolean isMultiProcessEnabled() { return false; }
    public boolean isNativeWebViewZygoteEnabled() { return false; }
    public Application getApplication() { return WebViewFactory.application(); }
    public String getDataDirectorySuffix() { return WebViewFactory.dataSuffix; }
    public String getErrorString(Context context, int code) { return WebViewFactory.errorText(code); }
    public int getPackageId(Resources resources, String packageName) { return WebViewFactory.resourceId(); }
    public void addWebViewAssetPath(Context context) {}
    public void drawWebViewFunctor(Canvas canvas, int functor) { WebViewFactory.drawFunctor(canvas, functor); }
    public WebViewFactory.StartupTimestamps getStartupTimestamps() { return WebViewFactory.TIMES; }
    public SelectionActionMenuClient getSelectionActionMenuClient(Context context) { return new SelectionActionMenuClient(); }
}
