package es.raul.asteroid.navegador;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.webkit.ConsoleMessage;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

/** Navegador sencillo: una barra de dirección sobre el motor web del sistema. */
public final class WebActivity extends Activity {
    private static final String TAG = "Navegador";
    private static final String HOME = "https://duckduckgo.com/";

    private WebView web;
    private EditText address;
    private ProgressBar progress;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        float dp = getResources().getDisplayMetrics().density;
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Color.WHITE);
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.ime());
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            return WindowInsets.CONSUMED;
        });

        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setBackgroundColor(0xFFF0F4F9);
        bar.addView(button("‹", R.string.back, v -> onBackPressed()), new LinearLayout.LayoutParams((int) (44 * dp), (int) (48 * dp)));
        address = new EditText(this);
        address.setSingleLine(true);
        address.setTextSize(16);
        address.setHint(R.string.address);
        address.setBackgroundColor(Color.TRANSPARENT);
        address.setSelectAllOnFocus(true);
        address.setInputType(EditorInfo.TYPE_CLASS_TEXT | EditorInfo.TYPE_TEXT_VARIATION_URI);
        address.setImeOptions(EditorInfo.IME_ACTION_GO);
        address.setOnEditorActionListener((v, action, event) -> {
            go(address.getText().toString().trim());
            return true;
        });
        bar.addView(address, new LinearLayout.LayoutParams(0, (int) (48 * dp), 1));
        bar.addView(button("↻", R.string.reload, v -> web.reload()), new LinearLayout.LayoutParams((int) (48 * dp), (int) (48 * dp)));
        root.addView(bar);

        progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progress.setMax(100);
        root.addView(progress, new LinearLayout.LayoutParams(-1, (int) (3 * dp)));

        web = new WebView(this);
        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setUseWideViewPort(true);
        settings.setLoadWithOverviewMode(true);
        settings.setBuiltInZoomControls(true);
        settings.setDisplayZoomControls(false);
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                String url = request.getUrl().toString();
                if (url.matches("(?i)^(https?|about|data|blob|javascript):.*")) return false;
                openOutside(view, url);
                return true;
            }

            @Override
            public void onPageStarted(WebView view, String url, Bitmap icon) {
                Log.i(TAG, "empieza " + url);
                address.setText(url);
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                Log.i(TAG, "termina " + url + " «" + view.getTitle() + "»");
                address.setText(url);
            }
        });
        web.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onProgressChanged(WebView view, int value) {
                progress.setProgress(value);
                progress.setVisibility(value < 100 ? View.VISIBLE : View.INVISIBLE);
            }

            @Override
            public boolean onConsoleMessage(ConsoleMessage m) {
                Log.i(TAG, "consola: " + m.message() + " (" + m.sourceId() + ":" + m.lineNumber() + ")");
                return true;
            }
        });
        root.addView(web, new LinearLayout.LayoutParams(-1, 0, 1));
        setContentView(root);
        open(getIntent());
    }

    private TextView button(String text, int description, View.OnClickListener action) {
        TextView b = new TextView(this);
        b.setText(text);
        b.setTextSize(24);
        b.setTextColor(0xFF1F1F1F);
        b.setGravity(Gravity.CENTER);
        b.setContentDescription(getString(description));
        b.setOnClickListener(action);
        return b;
    }

    private void open(Intent intent) {
        Uri data = intent == null ? null : intent.getData();
        go(data != null ? data.toString() : HOME);
    }

    /**
     * Enlaces que no son páginas. De un intent: solo se usa su página
     * alternativa: una web no elige qué parte de otra app se abre.
     */
    private void openOutside(WebView view, String url) {
        if (url.regionMatches(true, 0, "intent:", 0, 7)) {
            for (String part : url.substring(url.lastIndexOf('#') + 1).split(";")) {
                if (!part.startsWith("S.browser_fallback_url=")) continue;
                String page = Uri.decode(part.substring(part.indexOf('=') + 1));
                if (page.matches("(?i)^https?://.*")) view.loadUrl(page);
                return;
            }
            return;
        }
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)).addCategory(Intent.CATEGORY_BROWSABLE));
        } catch (RuntimeException e) {
            Log.i(TAG, "sin app para " + url);
        }
    }

    /** Una dirección se abre; cualquier otra cosa se busca. */
    private void go(String text) {
        if (text.isEmpty()) return;
        String url = text;
        if (!text.matches("^[a-zA-Z][a-zA-Z0-9+.-]*:.*")) {
            url = text.contains(".") && !text.contains(" ") ? "https://" + text : HOME + "?q=" + Uri.encode(text);
        }
        address.setText(url);
        address.clearFocus();
        web.loadUrl(url);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (intent.getData() != null) open(intent);
    }

    @Override
    protected void onResume() {
        super.onResume();
        web.onResume();
    }

    @Override
    protected void onPause() {
        web.onPause();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        web.destroy();
        super.onDestroy();
    }

    @Override
    public void onBackPressed() {
        if (web.canGoBack()) web.goBack(); else super.onBackPressed();
    }
}
