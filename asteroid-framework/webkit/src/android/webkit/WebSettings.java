package android.webkit;

import android.content.Context;

public abstract class WebSettings {
    public enum LayoutAlgorithm { NORMAL, SINGLE_COLUMN, NARROW_COLUMNS, TEXT_AUTOSIZING }
    public enum TextSize {
        SMALLEST(50), SMALLER(75), NORMAL(100), LARGER(150), LARGEST(200);
        final int value;
        TextSize(int v) { value = v; }
    }
    public enum ZoomDensity {
        FAR(150), MEDIUM(100), CLOSE(75);
        final int value;
        ZoomDensity(int v) { value = v; }
        public int getValue() { return value; }
    }
    public enum RenderPriority { NORMAL, HIGH, LOW }
    public enum PluginState { ON, ON_DEMAND, OFF }

    public static final int LOAD_DEFAULT = -1;
    public static final int LOAD_NORMAL = 0;
    public static final int LOAD_CACHE_ELSE_NETWORK = 1;
    public static final int LOAD_NO_CACHE = 2;
    public static final int LOAD_CACHE_ONLY = 3;
    public static final int MIXED_CONTENT_ALWAYS_ALLOW = 0;
    public static final int MIXED_CONTENT_NEVER_ALLOW = 1;
    public static final int MIXED_CONTENT_COMPATIBILITY_MODE = 2;
    public static final int FORCE_DARK_OFF = 0;
    public static final int FORCE_DARK_AUTO = 1;
    public static final int FORCE_DARK_ON = 2;
    public static final int MENU_ITEM_NONE = 0;
    public static final int MENU_ITEM_SHARE = 1;
    public static final int MENU_ITEM_WEB_SEARCH = 2;
    public static final int MENU_ITEM_PROCESS_TEXT = 4;

    public WebSettings() {}

    public static String getDefaultUserAgent(Context context) {
        return WebViewFactory.getProvider().getStatics().getDefaultUserAgent(context);
    }

    public synchronized void setTextSize(TextSize t) { setTextZoom(t.value); }
    public synchronized TextSize getTextSize() {
        TextSize best = null;
        int diff = Integer.MAX_VALUE, now = getTextZoom();
        for (TextSize t : TextSize.values()) {
            int d = Math.abs(now - t.value);
            if (d < diff) { diff = d; best = t; }
        }
        return best;
    }
    public void setUseDoubleTree(boolean use) {}
    public boolean getUseDoubleTree() { return false; }
    public void setForceDark(int mode) {}
    public int getForceDark() { return FORCE_DARK_AUTO; }
    public void setAlgorithmicDarkeningAllowed(boolean allow) {}
    public boolean isAlgorithmicDarkeningAllowed() { return false; }
    public abstract void setEnableSmoothTransition(boolean enable);
    public abstract boolean enableSmoothTransition();
    public abstract void setSupportZoom(boolean value);
    public abstract boolean supportZoom();
    public abstract void setMediaPlaybackRequiresUserGesture(boolean value);
    public abstract boolean getMediaPlaybackRequiresUserGesture();
    public abstract void setBuiltInZoomControls(boolean value);
    public abstract boolean getBuiltInZoomControls();
    public abstract void setDisplayZoomControls(boolean value);
    public abstract boolean getDisplayZoomControls();
    public abstract void setAllowFileAccess(boolean value);
    public abstract boolean getAllowFileAccess();
    public abstract void setAllowContentAccess(boolean value);
    public abstract boolean getAllowContentAccess();
    public abstract void setLoadWithOverviewMode(boolean value);
    public abstract boolean getLoadWithOverviewMode();
    public abstract void setSaveFormData(boolean value);
    public abstract boolean getSaveFormData();
    public abstract void setSavePassword(boolean value);
    public abstract boolean getSavePassword();
    public abstract void setTextZoom(int value);
    public abstract int getTextZoom();
    public abstract void setAcceptThirdPartyCookies(boolean value);
    public abstract boolean getAcceptThirdPartyCookies();
    public abstract void setDefaultZoom(ZoomDensity value);
    public abstract ZoomDensity getDefaultZoom();
    public abstract void setLightTouchEnabled(boolean value);
    public abstract boolean getLightTouchEnabled();
    public abstract void setUserAgent(int value);
    public abstract int getUserAgent();
    public abstract void setUseWideViewPort(boolean value);
    public abstract boolean getUseWideViewPort();
    public abstract void setSupportMultipleWindows(boolean value);
    public abstract boolean supportMultipleWindows();
    public abstract void setLayoutAlgorithm(LayoutAlgorithm value);
    public abstract LayoutAlgorithm getLayoutAlgorithm();
    public abstract void setStandardFontFamily(String value);
    public abstract String getStandardFontFamily();
    public abstract void setFixedFontFamily(String value);
    public abstract String getFixedFontFamily();
    public abstract void setSansSerifFontFamily(String value);
    public abstract String getSansSerifFontFamily();
    public abstract void setSerifFontFamily(String value);
    public abstract String getSerifFontFamily();
    public abstract void setCursiveFontFamily(String value);
    public abstract String getCursiveFontFamily();
    public abstract void setFantasyFontFamily(String value);
    public abstract String getFantasyFontFamily();
    public abstract void setMinimumFontSize(int value);
    public abstract int getMinimumFontSize();
    public abstract void setMinimumLogicalFontSize(int value);
    public abstract int getMinimumLogicalFontSize();
    public abstract void setDefaultFontSize(int value);
    public abstract int getDefaultFontSize();
    public abstract void setDefaultFixedFontSize(int value);
    public abstract int getDefaultFixedFontSize();
    public abstract void setLoadsImagesAutomatically(boolean value);
    public abstract boolean getLoadsImagesAutomatically();
    public abstract void setBlockNetworkImage(boolean value);
    public abstract boolean getBlockNetworkImage();
    public abstract void setBlockNetworkLoads(boolean value);
    public abstract boolean getBlockNetworkLoads();
    public abstract void setJavaScriptEnabled(boolean value);
    public abstract boolean getJavaScriptEnabled();
    public abstract void setAllowUniversalAccessFromFileURLs(boolean value);
    public abstract boolean getAllowUniversalAccessFromFileURLs();
    public abstract void setAllowFileAccessFromFileURLs(boolean value);
    public abstract boolean getAllowFileAccessFromFileURLs();
    public abstract void setPluginsEnabled(boolean value);
    public abstract boolean getPluginsEnabled();
    public abstract void setPluginState(PluginState value);
    public abstract PluginState getPluginState();
    public abstract void setDatabasePath(String value);
    public abstract String getDatabasePath();
    public abstract void setDatabaseEnabled(boolean value);
    public abstract boolean getDatabaseEnabled();
    public abstract void setDomStorageEnabled(boolean value);
    public abstract boolean getDomStorageEnabled();
    public abstract void setJavaScriptCanOpenWindowsAutomatically(boolean value);
    public abstract boolean getJavaScriptCanOpenWindowsAutomatically();
    public abstract void setDefaultTextEncodingName(String value);
    public abstract String getDefaultTextEncodingName();
    public abstract void setUserAgentString(String value);
    public abstract String getUserAgentString();
    public abstract void setCacheMode(int value);
    public abstract int getCacheMode();
    public abstract void setMixedContentMode(int value);
    public abstract int getMixedContentMode();
    public abstract void setOffscreenPreRaster(boolean value);
    public abstract boolean getOffscreenPreRaster();
    public abstract void setSafeBrowsingEnabled(boolean value);
    public abstract boolean getSafeBrowsingEnabled();
    public abstract void setDisabledActionModeMenuItems(int value);
    public abstract int getDisabledActionModeMenuItems();
    public abstract void setNavDump(boolean value);
    public abstract boolean getNavDump();
    public abstract void setUseWebViewBackgroundForOverscrollBackground(boolean value);
    public abstract boolean getUseWebViewBackgroundForOverscrollBackground();
    public abstract void setVideoOverlayForEmbeddedEncryptedVideoEnabled(boolean value);
    public abstract boolean getVideoOverlayForEmbeddedEncryptedVideoEnabled();
    public abstract void setGeolocationDatabasePath(String value);
    public abstract void setAppCacheEnabled(boolean value);
    public abstract void setAppCachePath(String value);
    public abstract void setAppCacheMaxSize(long value);
    public abstract void setGeolocationEnabled(boolean value);
    public abstract void setNeedInitialFocus(boolean value);
    public abstract void setRenderPriority(RenderPriority value);
}
