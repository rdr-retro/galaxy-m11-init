package android.webkit;

import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import java.util.List;

/** Lo que ofrece el paquete del motor web al sistema. */
public interface WebViewFactoryProvider {
    interface Statics {
        String findAddress(String addr);
        String getDefaultUserAgent(Context context);
        void freeMemoryForTests();
        void setWebContentsDebuggingEnabled(boolean enable);
        void clearClientCertPreferences(Runnable onCleared);
        void enableSlowWholeDocumentDraw();
        Uri[] parseFileChooserResult(int resultCode, Intent intent);
        void initSafeBrowsing(Context context, ValueCallback<Boolean> callback);
        void setSafeBrowsingWhitelist(List<String> hosts, ValueCallback<Boolean> callback);
        Uri getSafeBrowsingPrivacyPolicyUrl();
        boolean isMultiProcessEnabled();
        String getVariationsHeader();
    }

    Statics getStatics();
    WebViewProvider createWebView(WebView webView, WebView.PrivateAccess privateAccess);
    GeolocationPermissions getGeolocationPermissions();
    CookieManager getCookieManager();
    TokenBindingService getTokenBindingService();
    TracingController getTracingController();
    ServiceWorkerController getServiceWorkerController();
    WebIconDatabase getWebIconDatabase();
    WebStorage getWebStorage();
    WebViewDatabase getWebViewDatabase(Context context);
    ClassLoader getWebViewClassLoader();
    PacProcessor getPacProcessor();
    PacProcessor createPacProcessor();
}
