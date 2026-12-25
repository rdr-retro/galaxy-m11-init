package android.webkit;

public class JsPromptResult extends JsResult {
    private String text;

    public JsPromptResult(ResultReceiver receiver) { super(receiver); }
    public void confirm(String result) { text = result; confirm(); }
    public String getStringResult() { return text; }
}
