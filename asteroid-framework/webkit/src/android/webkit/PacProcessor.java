package android.webkit;

import android.net.Network;

public interface PacProcessor {
    static PacProcessor getInstance() { return WebViewFactory.getProvider().getPacProcessor(); }
    static PacProcessor createInstance() { return WebViewFactory.getProvider().createPacProcessor(); }
    boolean setProxyScript(String script);
    String findProxyForUrl(String url);
    default void release() {}
    default void setNetwork(Network network) {}
    default Network getNetwork() { return null; }
}
