package android.webkit;

import android.content.Intent;
import android.graphics.Bitmap;
import android.net.Uri;
import android.os.Message;
import android.view.View;

public class WebChromeClient {
    public interface CustomViewCallback { void onCustomViewHidden(); }

    public abstract static class FileChooserParams {
        public static final int MODE_OPEN = 0;
        public static final int MODE_OPEN_MULTIPLE = 1;
        public static final int MODE_OPEN_FOLDER = 2;
        public static final int MODE_SAVE = 3;
        public static final int PERMISSION_MODE_READ = 0;
        public static final int PERMISSION_MODE_READ_WRITE = 1;

        public FileChooserParams() {}
        public static Uri[] parseResult(int resultCode, Intent data) {
            return WebViewFactory.getProvider().getStatics().parseFileChooserResult(resultCode, data);
        }
        public abstract int getMode();
        public abstract String[] getAcceptTypes();
        public abstract boolean isCaptureEnabled();
        public abstract CharSequence getTitle();
        public abstract String getFilenameHint();
        public abstract Intent createIntent();
        public int getPermissionMode() { return PERMISSION_MODE_READ; }
    }

    public WebChromeClient() {}

    public void onProgressChanged(WebView view, int newProgress) {}
    public void onReceivedTitle(WebView view, String title) {}
    public void onReceivedIcon(WebView view, Bitmap icon) {}
    public void onReceivedTouchIconUrl(WebView view, String url, boolean precomposed) {}
    public void onShowCustomView(View view, CustomViewCallback callback) {}
    public void onShowCustomView(View view, int orientation, CustomViewCallback callback) {}
    public void onHideCustomView() {}
    public boolean onCreateWindow(WebView view, boolean isDialog, boolean isUserGesture, Message resultMsg) { return false; }
    public void onRequestFocus(WebView view) {}
    public void onCloseWindow(WebView window) {}
    public boolean onJsAlert(WebView view, String url, String message, JsResult result) { return false; }
    public boolean onJsConfirm(WebView view, String url, String message, JsResult result) { return false; }
    public boolean onJsPrompt(WebView view, String url, String message, String value, JsPromptResult result) { return false; }
    public boolean onJsBeforeUnload(WebView view, String url, String message, JsResult result) { return false; }
    public void onExceededDatabaseQuota(String url, String id, long quota, long estimated, long total, WebStorage.QuotaUpdater updater) {
        updater.updateQuota(quota);
    }
    public void onReachedMaxAppCacheSize(long required, long quota, WebStorage.QuotaUpdater updater) { updater.updateQuota(quota); }
    public void onGeolocationPermissionsShowPrompt(String origin, GeolocationPermissions.Callback callback) {}
    public void onGeolocationPermissionsHidePrompt() {}
    public void onPermissionRequest(PermissionRequest request) { request.deny(); }
    public void onPermissionRequestCanceled(PermissionRequest request) {}
    public boolean onJsTimeout() { return true; }
    public void onConsoleMessage(String message, int lineNumber, String sourceID) {}
    public boolean onConsoleMessage(ConsoleMessage m) {
        onConsoleMessage(m.message(), m.lineNumber(), m.sourceId());
        return false;
    }
    public Bitmap getDefaultVideoPoster() { return null; }
    public View getVideoLoadingProgressView() { return null; }
    public void getVisitedHistory(ValueCallback<String[]> callback) {}
    public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) { return false; }
    public void openFileChooser(ValueCallback<Uri> file, String acceptType, String capture) { file.onReceiveValue(null); }
}
