package android.webkit;

import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Picture;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.net.http.SslCertificate;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.Message;
import android.print.PrintDocumentAdapter;
import android.util.AttributeSet;
import android.util.SparseArray;
import android.view.DragEvent;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.PointerIcon;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewStructure;
import android.view.WindowInsets;
import android.view.accessibility.AccessibilityNodeProvider;
import android.view.autofill.AutofillValue;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.textclassifier.TextClassifier;
import android.widget.AbsoluteLayout;
import java.io.File;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Executor;

/** Vista que enseña páginas web con el motor instalado en el sistema. */
public class WebView extends AbsoluteLayout implements ViewGroup.OnHierarchyChangeListener {
    public static final String SCHEME_TEL = "tel:";
    public static final String SCHEME_MAILTO = "mailto:";
    public static final String SCHEME_GEO = "geo:0,0?q=";
    public static final int RENDERER_PRIORITY_WAIVED = 0;
    public static final int RENDERER_PRIORITY_BOUND = 1;
    public static final int RENDERER_PRIORITY_IMPORTANT = 2;

    public interface FindListener { void onFindResultReceived(int active, int count, boolean done); }
    public interface PictureListener { void onNewPicture(WebView view, Picture picture); }
    public abstract static class VisualStateCallback {
        public VisualStateCallback() {}
        public abstract void onComplete(long requestId);
    }

    public class WebViewTransport {
        private WebView view;
        public synchronized void setWebView(WebView v) { view = v; }
        public synchronized WebView getWebView() { return view; }
    }

    public static class HitTestResult {
        public static final int UNKNOWN_TYPE = 0;
        public static final int ANCHOR_TYPE = 1;
        public static final int PHONE_TYPE = 2;
        public static final int GEO_TYPE = 3;
        public static final int EMAIL_TYPE = 4;
        public static final int IMAGE_TYPE = 5;
        public static final int IMAGE_ANCHOR_TYPE = 6;
        public static final int SRC_ANCHOR_TYPE = 7;
        public static final int SRC_IMAGE_ANCHOR_TYPE = 8;
        public static final int EDIT_TEXT_TYPE = 9;
        private int type;
        private String extra;

        public HitTestResult() {}
        public void setType(int v) { type = v; }
        public void setExtra(String v) { extra = v; }
        public int getType() { return type; }
        public String getExtra() { return extra; }
    }

    /** Lo que el motor puede hacer con la vista por debajo de WebView. */
    public class PrivateAccess {
        public int super_getScrollBarStyle() { return WebView.super.getScrollBarStyle(); }
        public void super_scrollTo(int x, int y) { WebView.super.scrollTo(x, y); }
        public void super_computeScroll() { WebView.super.computeScroll(); }
        public boolean super_onHoverEvent(MotionEvent e) { return WebView.super.onHoverEvent(e); }
        public boolean super_performAccessibilityAction(int action, Bundle args) { return WebView.super.performAccessibilityAction(action, args); }
        public boolean super_performLongClick() { return WebView.super.performLongClick(); }
        public boolean super_setFrame(int l, int t, int r, int b) { return false; }
        public boolean super_dispatchKeyEvent(KeyEvent e) { return WebView.super.dispatchKeyEvent(e); }
        public boolean super_onGenericMotionEvent(MotionEvent e) { return WebView.super.onGenericMotionEvent(e); }
        public boolean super_requestFocus(int direction, Rect previous) { return WebView.super.requestFocus(direction, previous); }
        public void super_setLayoutParams(ViewGroup.LayoutParams params) { WebView.super.setLayoutParams(params); }
        public void super_startActivityForResult(Intent intent, int request) {
            if (getContext() instanceof android.app.Activity) ((android.app.Activity) getContext()).startActivityForResult(intent, request);
        }
        public void super_onDrawVerticalScrollBar(Canvas c, Drawable bar, int l, int t, int r, int b) {}
        public void overScrollBy(int dx, int dy, int x, int y, int rangeX, int rangeY, int maxX, int maxY, boolean touch) {
            WebView.this.overScrollBy(dx, dy, x, y, rangeX, rangeY, maxX, maxY, touch);
        }
        public void awakenScrollBars(int duration) { WebView.this.awakenScrollBars(duration); }
        public void awakenScrollBars(int duration, boolean invalidate) { WebView.this.awakenScrollBars(duration, invalidate); }
        public float getVerticalScrollFactor() { return 64 * getResources().getDisplayMetrics().density; }
        public float getHorizontalScrollFactor() { return getVerticalScrollFactor(); }
        public void setMeasuredDimension(int w, int h) { WebView.this.setMeasuredDimension(w, h); }
        public void onScrollChanged(int l, int t, int oldl, int oldt) { WebView.this.onScrollChanged(l, t, oldl, oldt); }
        public int getHorizontalScrollbarHeight() { return WebView.this.getHorizontalScrollbarHeight(); }
        public void super_onDrawHorizontalScrollBar(Canvas c, Drawable bar, int l, int t, int r, int b) {}
    }

    private WebViewProvider provider;
    private final Looper thread = Looper.myLooper();

    public WebView(Context context) { this(context, null); }
    public WebView(Context context, AttributeSet attrs) { this(context, attrs, android.R.attr.webViewStyle); }
    public WebView(Context context, AttributeSet attrs, int style) { this(context, attrs, style, 0); }
    public WebView(Context context, AttributeSet attrs, int style, int res) { this(context, attrs, style, res, null, false); }
    public WebView(Context context, AttributeSet attrs, int style, boolean privateBrowsing) {
        this(context, attrs, style, 0, null, privateBrowsing);
    }

    protected WebView(Context context, AttributeSet attrs, int style, int res, Map<String, Object> interfaces, boolean privateBrowsing) {
        super(context, attrs, style, res);
        if (context == null) throw new IllegalArgumentException("Invalid context argument");
        if (thread == null) throw new RuntimeException("WebView cannot be initialized on a thread that has no Looper.");
        setFocusable(true);
        setFocusableInTouchMode(true);
        setWillNotDraw(false);
        provider().init(interfaces, privateBrowsing);
    }

    /** El constructor de View ya llama a métodos de aquí. */
    private WebViewProvider provider() {
        if (provider == null) provider = WebViewFactory.getProvider().createWebView(this, new PrivateAccess());
        return provider;
    }

    private WebViewProvider.ViewDelegate view() { return provider().getViewDelegate(); }
    private WebViewProvider.ScrollDelegate scroll() { return provider().getScrollDelegate(); }

    private void check() {
        if (thread != null && Looper.myLooper() != thread) {
            Throwable t = new Throwable("A WebView method was called on thread '" + Thread.currentThread().getName()
                    + "'. All WebView methods must be called on the same thread.");
            throw new RuntimeException(t);
        }
    }

    public WebViewProvider getWebViewProvider() { return provider; }
    public Looper getWebViewLooper() { return thread; }
    public static PackageInfo getCurrentWebViewPackage() { return WebViewFactory.getLoadedPackageInfo(); }
    public static ClassLoader getWebViewClassLoader() { return WebViewFactory.getProvider().getWebViewClassLoader(); }
    public static void setWebContentsDebuggingEnabled(boolean on) { statics().setWebContentsDebuggingEnabled(on); }
    public static void enableSlowWholeDocumentDraw() { statics().enableSlowWholeDocumentDraw(); }
    public static void clearClientCertPreferences(Runnable done) { statics().clearClientCertPreferences(done); }
    public static void startSafeBrowsing(Context context, ValueCallback<Boolean> callback) { statics().initSafeBrowsing(context, callback); }
    public static void setSafeBrowsingWhitelist(List<String> hosts, ValueCallback<Boolean> callback) { statics().setSafeBrowsingWhitelist(hosts, callback); }
    public static void setSafeBrowsingAllowlist(java.util.Set<String> hosts, ValueCallback<Boolean> callback) {
        statics().setSafeBrowsingWhitelist(new java.util.ArrayList<>(hosts), callback);
    }
    public static Uri getSafeBrowsingPrivacyPolicyUrl() { return statics().getSafeBrowsingPrivacyPolicyUrl(); }
    public static String findAddress(String text) { return statics().findAddress(text); }
    public static void setDataDirectorySuffix(String suffix) { WebViewFactory.dataSuffix = suffix; }
    public static void disableWebView() { throw new IllegalStateException("Can't disable WebView: WebView already initialized"); }
    public static void enablePlatformNotifications() {}
    public static void disablePlatformNotifications() {}
    private static WebViewFactoryProvider.Statics statics() { return WebViewFactory.getProvider().getStatics(); }

    // Navegación y contenido.

    public void evaluateJavascript(String script, ValueCallback<String> callback) { check(); provider().evaluateJavaScript(script, callback); }
    public void postVisualStateCallback(long id, VisualStateCallback callback) { check(); provider().insertVisualStateCallback(id, callback); }
    public void postWebMessage(WebMessage message, Uri target) { check(); provider().postMessageToMainFrame(message, target); }
    public void setWebViewRenderProcessClient(WebViewRenderProcessClient client) { check(); provider().setWebViewRenderProcessClient(null, client); }
    public PrintDocumentAdapter createPrintDocumentAdapter() { return createPrintDocumentAdapter("default"); }
    public void zoomBy(float factor) {
        check();
        if (factor < 0.01f || factor > 100f) throw new IllegalArgumentException("zoomFactor must be between 0.01 and 100.");
        provider().zoomBy(factor);
    }
    void notifyFindDialogDismissed() { check(); provider().notifyFindDialogDismissed(); }
    public void setHorizontalScrollbarOverlay(boolean overlay) { check(); provider().setHorizontalScrollbarOverlay(overlay); }
    public void setVerticalScrollbarOverlay(boolean overlay) { check(); provider().setVerticalScrollbarOverlay(overlay); }
    public boolean overlayHorizontalScrollbar() { check(); return provider().overlayHorizontalScrollbar(); }
    public boolean overlayVerticalScrollbar() { check(); return provider().overlayVerticalScrollbar(); }
    public int getVisibleTitleHeight() { check(); return provider().getVisibleTitleHeight(); }
    public SslCertificate getCertificate() { check(); return provider().getCertificate(); }
    public void setCertificate(SslCertificate certificate) { check(); provider().setCertificate(certificate); }
    public void savePassword(String host, String username, String password) { check(); provider().savePassword(host, username, password); }
    public void setHttpAuthUsernamePassword(String host, String realm, String username, String password) { check(); provider().setHttpAuthUsernamePassword(host, realm, username, password); }
    public String[] getHttpAuthUsernamePassword(String host, String realm) { check(); return provider().getHttpAuthUsernamePassword(host, realm); }
    public void destroy() { check(); provider().destroy(); }
    public void setNetworkAvailable(boolean up) { check(); provider().setNetworkAvailable(up); }
    public WebBackForwardList saveState(Bundle out) { check(); return provider().saveState(out); }
    public boolean savePicture(Bundle b, File dest) { check(); return provider().savePicture(b, dest); }
    public boolean restorePicture(Bundle b, File src) { check(); return provider().restorePicture(b, src); }
    public WebBackForwardList restoreState(Bundle in) { check(); return provider().restoreState(in); }
    public void loadUrl(String url, Map<String, String> headers) { check(); provider().loadUrl(url, headers); }
    public void loadUrl(String url) { check(); provider().loadUrl(url); }
    public void postUrl(String url, byte[] data) { check(); provider().postUrl(url, data); }
    public void loadData(String data, String mimeType, String encoding) { check(); provider().loadData(data, mimeType, encoding); }
    public void loadDataWithBaseURL(String base, String data, String mimeType, String encoding, String history) { check(); provider().loadDataWithBaseURL(base, data, mimeType, encoding, history); }
    public void saveWebArchive(String filename) { check(); provider().saveWebArchive(filename); }
    public void saveWebArchive(String basename, boolean autoname, ValueCallback<String> callback) { check(); provider().saveWebArchive(basename, autoname, callback); }
    public void stopLoading() { check(); provider().stopLoading(); }
    public void reload() { check(); provider().reload(); }
    public boolean canGoBack() { check(); return provider().canGoBack(); }
    public void goBack() { check(); provider().goBack(); }
    public boolean canGoForward() { check(); return provider().canGoForward(); }
    public void goForward() { check(); provider().goForward(); }
    public boolean canGoBackOrForward(int steps) { check(); return provider().canGoBackOrForward(steps); }
    public void goBackOrForward(int steps) { check(); provider().goBackOrForward(steps); }
    public boolean isPrivateBrowsingEnabled() { check(); return provider().isPrivateBrowsingEnabled(); }
    public boolean pageUp(boolean top) { check(); return provider().pageUp(top); }
    public boolean pageDown(boolean bottom) { check(); return provider().pageDown(bottom); }
    public void clearView() { check(); provider().clearView(); }
    public Picture capturePicture() { check(); return provider().capturePicture(); }
    public PrintDocumentAdapter createPrintDocumentAdapter(String name) { check(); return provider().createPrintDocumentAdapter(name); }
    public float getScale() { check(); return provider().getScale(); }
    public void setInitialScale(int percent) { check(); provider().setInitialScale(percent); }
    public void invokeZoomPicker() { check(); provider().invokeZoomPicker(); }
    public HitTestResult getHitTestResult() { check(); return provider().getHitTestResult(); }
    public void requestFocusNodeHref(Message href) { check(); provider().requestFocusNodeHref(href); }
    public void requestImageRef(Message msg) { check(); provider().requestImageRef(msg); }
    public String getUrl() { check(); return provider().getUrl(); }
    public String getOriginalUrl() { check(); return provider().getOriginalUrl(); }
    public String getTitle() { check(); return provider().getTitle(); }
    public Bitmap getFavicon() { check(); return provider().getFavicon(); }
    public String getTouchIconUrl() { check(); return provider().getTouchIconUrl(); }
    public int getProgress() { check(); return provider().getProgress(); }
    public int getContentHeight() { check(); return provider().getContentHeight(); }
    public int getContentWidth() { check(); return provider().getContentWidth(); }
    public void pauseTimers() { check(); provider().pauseTimers(); }
    public void resumeTimers() { check(); provider().resumeTimers(); }
    public void onPause() { check(); provider().onPause(); }
    public void onResume() { check(); provider().onResume(); }
    public boolean isPaused() { check(); return provider().isPaused(); }
    public void freeMemory() { check(); provider().freeMemory(); }
    public void clearCache(boolean includeDiskFiles) { check(); provider().clearCache(includeDiskFiles); }
    public void clearFormData() { check(); provider().clearFormData(); }
    public void clearHistory() { check(); provider().clearHistory(); }
    public void clearSslPreferences() { check(); provider().clearSslPreferences(); }
    public WebBackForwardList copyBackForwardList() { check(); return provider().copyBackForwardList(); }
    public void setFindListener(FindListener listener) { check(); provider().setFindListener(listener); }
    public void findNext(boolean forward) { check(); provider().findNext(forward); }
    public int findAll(String text) { check(); return provider().findAll(text); }
    public void findAllAsync(String text) { check(); provider().findAllAsync(text); }
    public boolean showFindDialog(String text, boolean showIme) { check(); return provider().showFindDialog(text, showIme); }
    public void clearMatches() { check(); provider().clearMatches(); }
    public void documentHasImages(Message response) { check(); provider().documentHasImages(response); }
    public void setWebViewClient(WebViewClient client) { check(); provider().setWebViewClient(client); }
    public WebViewClient getWebViewClient() { check(); return provider().getWebViewClient(); }
    public WebViewRenderProcess getWebViewRenderProcess() { check(); return provider().getWebViewRenderProcess(); }
    public void setWebViewRenderProcessClient(Executor executor, WebViewRenderProcessClient client) { check(); provider().setWebViewRenderProcessClient(executor, client); }
    public WebViewRenderProcessClient getWebViewRenderProcessClient() { check(); return provider().getWebViewRenderProcessClient(); }
    public void setDownloadListener(DownloadListener listener) { check(); provider().setDownloadListener(listener); }
    public void setWebChromeClient(WebChromeClient client) { check(); provider().setWebChromeClient(client); }
    public WebChromeClient getWebChromeClient() { check(); return provider().getWebChromeClient(); }
    public void setPictureListener(PictureListener listener) { check(); provider().setPictureListener(listener); }
    public void addJavascriptInterface(Object object, String name) { check(); provider().addJavascriptInterface(object, name); }
    public void removeJavascriptInterface(String name) { check(); provider().removeJavascriptInterface(name); }
    public WebMessagePort[] createWebMessageChannel() { check(); return provider().createWebMessageChannel(); }
    public WebSettings getSettings() { check(); return provider().getSettings(); }
    public void setMapTrackballToArrowKeys(boolean set) { check(); provider().setMapTrackballToArrowKeys(set); }
    public void flingScroll(int vx, int vy) { check(); provider().flingScroll(vx, vy); }
    public View getZoomControls() { check(); return provider().getZoomControls(); }
    public boolean canZoomIn() { check(); return provider().canZoomIn(); }
    public boolean canZoomOut() { check(); return provider().canZoomOut(); }
    public boolean zoomIn() { check(); return provider().zoomIn(); }
    public boolean zoomOut() { check(); return provider().zoomOut(); }
    public void setRendererPriorityPolicy(int priority, boolean waived) { check(); provider().setRendererPriorityPolicy(priority, waived); }
    public int getRendererRequestedPriority() { check(); return provider().getRendererRequestedPriority(); }
    public boolean getRendererPriorityWaivedWhenNotVisible() { check(); return provider().getRendererPriorityWaivedWhenNotVisible(); }
    public void setTextClassifier(TextClassifier classifier) { check(); provider().setTextClassifier(classifier); }
    public TextClassifier getTextClassifier() { check(); return provider().getTextClassifier(); }

    // Lo que recibe como vista.

    @Override public boolean shouldDelayChildPressedState() { return view().shouldDelayChildPressedState(); }
    @Override public AccessibilityNodeProvider getAccessibilityNodeProvider() { return view().getAccessibilityNodeProvider(); }
    @Override public void onProvideVirtualStructure(ViewStructure structure) { view().onProvideVirtualStructure(structure); }
    @Override public void onProvideAutofillVirtualStructure(ViewStructure structure, int flags) { view().onProvideAutofillVirtualStructure(structure, flags); }
    @Override public void onProvideContentCaptureStructure(ViewStructure structure, int flags) { view().onProvideContentCaptureStructure(structure, flags); }
    @Override public void autofill(SparseArray<AutofillValue> values) { view().autofill(values); }
    @Override public boolean onKeyDown(int keyCode, KeyEvent event) { return view().onKeyDown(keyCode, event); }
    @Override public boolean onKeyUp(int keyCode, KeyEvent event) { return view().onKeyUp(keyCode, event); }
    @Override public boolean onKeyMultiple(int keyCode, int count, KeyEvent event) { return view().onKeyMultiple(keyCode, count, event); }
    @Override public InputConnection onCreateInputConnection(EditorInfo attrs) { return view().onCreateInputConnection(attrs); }
    @Override public boolean onDragEvent(DragEvent event) { return view().onDragEvent(event); }
    @Override public void onWindowFocusChanged(boolean hasFocus) { super.onWindowFocusChanged(hasFocus); view().onWindowFocusChanged(hasFocus); }
    @Override public boolean dispatchKeyEvent(KeyEvent event) { return view().dispatchKeyEvent(event); }
    @Override public boolean onTouchEvent(MotionEvent event) { return view().onTouchEvent(event); }
    @Override public boolean onHoverEvent(MotionEvent event) { return view().onHoverEvent(event); }
    @Override public boolean onGenericMotionEvent(MotionEvent event) { return view().onGenericMotionEvent(event); }
    @Override public boolean onTrackballEvent(MotionEvent event) { return view().onTrackballEvent(event); }
    @Override public boolean requestChildRectangleOnScreen(View child, Rect rect, boolean immediate) { return view().requestChildRectangleOnScreen(child, rect, immediate); }
    @Override public boolean performLongClick() { return view().performLongClick(); }
    @Override public WindowInsets onApplyWindowInsets(WindowInsets insets) { return view().onApplyWindowInsets(insets); }
    @Override public PointerIcon onResolvePointerIcon(MotionEvent event, int pointer) { return view().onResolvePointerIcon(event, pointer); }
    @Override public boolean onCheckIsTextEditor() { return view().onCheckIsTextEditor(); }
    @Override public void onStartTemporaryDetach() { super.onStartTemporaryDetach(); view().onStartTemporaryDetach(); }
    @Override public void onFinishTemporaryDetach() { super.onFinishTemporaryDetach(); view().onFinishTemporaryDetach(); }
    @Override protected void onOverScrolled(int x, int y, boolean clampedX, boolean clampedY) { view().onOverScrolled(x, y, clampedX, clampedY); }
    @Override protected void onWindowVisibilityChanged(int visibility) { super.onWindowVisibilityChanged(visibility); view().onWindowVisibilityChanged(visibility); }
    @Override protected void onDraw(Canvas canvas) { view().onDraw(canvas); }
    @Override protected void onConfigurationChanged(Configuration config) { view().onConfigurationChanged(config); }
    @Override protected void onFocusChanged(boolean focused, int direction, Rect previous) { super.onFocusChanged(focused, direction, previous); view().onFocusChanged(focused, direction, previous); }
    @Override protected void onSizeChanged(int w, int h, int ow, int oh) { super.onSizeChanged(w, h, ow, oh); view().onSizeChanged(w, h, ow, oh); }
    @Override protected void onScrollChanged(int l, int t, int oldl, int oldt) { super.onScrollChanged(l, t, oldl, oldt); view().onScrollChanged(l, t, oldl, oldt); }
    @Override protected void onVisibilityChanged(View changed, int visibility) { super.onVisibilityChanged(changed, visibility); view().onVisibilityChanged(changed, visibility); }
    @Override protected void onAttachedToWindow() { super.onAttachedToWindow(); view().onAttachedToWindow(); }
    @Override protected void onDetachedFromWindow() { view().onDetachedFromWindow(); super.onDetachedFromWindow(); }
    @Override protected void onMeasure(int widthSpec, int heightSpec) {
        super.onMeasure(widthSpec, heightSpec);
        view().onMeasure(widthSpec, heightSpec);
    }
    @Override public void setLayoutParams(ViewGroup.LayoutParams params) { view().setLayoutParams(params); }
    @Override public void setOverScrollMode(int mode) { super.setOverScrollMode(mode); view().setOverScrollMode(mode); }
    @Override public void setScrollBarStyle(int style) { view().setScrollBarStyle(style); super.setScrollBarStyle(style); }
    @Override public void setBackgroundColor(int color) { view().setBackgroundColor(color); }
    @Override public void setLayerType(int type, Paint paint) { super.setLayerType(type, paint); view().setLayerType(type, paint); }
    @Override protected void dispatchDraw(Canvas canvas) { view().preDispatchDraw(canvas); super.dispatchDraw(canvas); }
    @Override public boolean requestFocus(int direction, Rect previous) { return view().requestFocus(direction, previous); }
    @Override public boolean performAccessibilityAction(int action, Bundle args) { return view().performAccessibilityAction(action, args); }
    @Override public CharSequence getAccessibilityClassName() { return WebView.class.getName(); }
    @Override public Handler getHandler() { return view().getHandler(super.getHandler()); }
    public void onChildViewAdded(View parent, View child) {}
    public void onChildViewRemoved(View parent, View child) {}
    public void onGlobalFocusChanged(View oldFocus, View newFocus) {}
    public void onActivityResult(int request, int result, Intent data) { view().onActivityResult(request, result, data); }

    @Override protected int computeHorizontalScrollRange() { return scroll().computeHorizontalScrollRange(); }
    @Override protected int computeHorizontalScrollOffset() { return scroll().computeHorizontalScrollOffset(); }
    @Override protected int computeVerticalScrollRange() { return scroll().computeVerticalScrollRange(); }
    @Override protected int computeVerticalScrollOffset() { return scroll().computeVerticalScrollOffset(); }
    @Override protected int computeVerticalScrollExtent() { return scroll().computeVerticalScrollExtent(); }
    @Override public void computeScroll() { scroll().computeScroll(); }
}
