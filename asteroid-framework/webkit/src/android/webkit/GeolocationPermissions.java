package android.webkit;

import java.util.Set;

public class GeolocationPermissions {
    public interface Callback { void invoke(String origin, boolean allow, boolean retain); }

    public GeolocationPermissions() {}
    public static GeolocationPermissions getInstance() { return WebViewFactory.getProvider().getGeolocationPermissions(); }
    public void getOrigins(ValueCallback<Set<String>> callback) {}
    public void getAllowed(String origin, ValueCallback<Boolean> callback) {}
    public void clear(String origin) {}
    public void allow(String origin) {}
    public void clearAll() {}
}
