package android.webkit;

import android.app.AlertDialog;
import android.content.Context;
import android.widget.EditText;

/** El diálogo de alert(), confirm() y prompt() cuando la app no pone el suyo. */
public class JsDialogHelper {
    public static final int ALERT = 1;
    public static final int CONFIRM = 2;
    public static final int PROMPT = 3;
    public static final int UNLOAD = 4;

    private final JsPromptResult result;
    private final int type;
    private final String value, message, url;

    public JsDialogHelper(JsPromptResult result, int type, String value, String message, String url) {
        this.result = result;
        this.type = type;
        this.value = value;
        this.message = message;
        this.url = url;
    }

    public boolean invokeCallback(WebChromeClient client, WebView view) {
        switch (type) {
            case ALERT: return client.onJsAlert(view, url, message, result);
            case CONFIRM: return client.onJsConfirm(view, url, message, result);
            case PROMPT: return client.onJsPrompt(view, url, message, value, result);
            case UNLOAD: return client.onJsBeforeUnload(view, url, message, result);
            default: throw new IllegalArgumentException("tipo " + type);
        }
    }

    public void showDialog(Context context) {
        AlertDialog.Builder b = new AlertDialog.Builder(context);
        String host = URLUtil.isNetworkUrl(url) ? android.net.Uri.parse(url).getHost() : null;
        if (host != null) b.setTitle(host);
        b.setMessage(message);
        final EditText input = type == PROMPT ? new EditText(context) : null;
        if (input != null) {
            input.setText(value);
            b.setView(input);
        }
        b.setPositiveButton(android.R.string.ok, (d, w) -> {
            if (input != null) result.confirm(input.getText().toString()); else result.confirm();
        });
        if (type != ALERT) b.setNegativeButton(android.R.string.cancel, (d, w) -> result.cancel());
        b.setOnCancelListener(d -> { if (type == ALERT) result.confirm(); else result.cancel(); });
        b.show();
    }
}
