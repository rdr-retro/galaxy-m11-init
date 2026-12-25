package android.webkit;

public class JsResult {
    public interface ResultReceiver { void onJsResultComplete(JsResult result); }

    private final ResultReceiver receiver;
    private boolean result;

    public JsResult(ResultReceiver receiver) { this.receiver = receiver; }
    public final void cancel() { result = false; receiver.onJsResultComplete(this); }
    public final void confirm() { result = true; receiver.onJsResultComplete(this); }
    public final boolean getResult() { return result; }
}
