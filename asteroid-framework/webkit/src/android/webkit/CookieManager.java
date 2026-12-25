package android.webkit;

public abstract class CookieManager {
    public CookieManager() {}
    public static CookieManager getInstance() { return WebViewFactory.getProvider().getCookieManager(); }
    public static boolean allowFileSchemeCookies() { return getInstance().allowFileSchemeCookiesImpl(); }
    public static void setAcceptFileSchemeCookies(boolean accept) { getInstance().setAcceptFileSchemeCookiesImpl(accept); }

    public abstract void setAcceptCookie(boolean accept);
    public abstract boolean acceptCookie();
    public abstract void setAcceptThirdPartyCookies(WebView webview, boolean accept);
    public abstract boolean acceptThirdPartyCookies(WebView webview);
    public abstract void setCookie(String url, String value);
    public abstract void setCookie(String url, String value, ValueCallback<Boolean> callback);
    public abstract String getCookie(String url);
    public abstract String getCookie(String url, boolean privateBrowsing);
    public abstract void removeSessionCookie();
    public abstract void removeSessionCookies(ValueCallback<Boolean> callback);
    public abstract void removeAllCookie();
    public abstract void removeAllCookies(ValueCallback<Boolean> callback);
    public abstract boolean hasCookies();
    public abstract boolean hasCookies(boolean privateBrowsing);
    public abstract void removeExpiredCookie();
    public abstract void flush();
    protected abstract boolean allowFileSchemeCookiesImpl();
    protected abstract void setAcceptFileSchemeCookiesImpl(boolean accept);
}
