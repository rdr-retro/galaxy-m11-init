package android.webkit;

import android.content.Context;

public abstract class WebViewDatabase {
    public WebViewDatabase() {}
    public static WebViewDatabase getInstance(Context context) { return WebViewFactory.getProvider().getWebViewDatabase(context); }
    public abstract boolean hasUsernamePassword();
    public abstract void clearUsernamePassword();
    public abstract boolean hasHttpAuthUsernamePassword();
    public abstract void clearHttpAuthUsernamePassword();
    public abstract void setHttpAuthUsernamePassword(String host, String realm, String username, String password);
    public abstract String[] getHttpAuthUsernamePassword(String host, String realm);
    public abstract boolean hasFormData();
    public abstract void clearFormData();
}
