package android.webkit;

import java.io.InputStream;
import java.util.Map;

public class WebResourceResponse {
    private boolean fixed;
    private String mimeType, encoding, reason;
    private int status;
    private Map<String, String> headers;
    private InputStream data;

    public WebResourceResponse(String mimeType, String encoding, InputStream data) {
        this.mimeType = mimeType;
        this.encoding = encoding;
        setData(data);
    }

    public WebResourceResponse(String mimeType, String encoding, int status, String reason,
            Map<String, String> headers, InputStream data) {
        this(mimeType, encoding, data);
        setStatusCodeAndReasonPhrase(status, reason);
        setResponseHeaders(headers);
    }

    /** La respuesta que da el motor: la app no puede cambiarla. */
    public WebResourceResponse(boolean fixed, String mimeType, String encoding, int status, String reason,
            Map<String, String> headers, InputStream data) {
        this.fixed = fixed;
        this.mimeType = mimeType;
        this.encoding = encoding;
        this.status = status;
        this.reason = reason;
        this.headers = headers;
        this.data = data;
    }

    private void check() {
        if (fixed) throw new IllegalStateException("This WebResourceResponse instance is immutable");
    }

    public void setMimeType(String v) { check(); mimeType = v; }
    public String getMimeType() { return mimeType; }
    public void setEncoding(String v) { check(); encoding = v; }
    public String getEncoding() { return encoding; }
    public void setStatusCodeAndReasonPhrase(int code, String phrase) {
        check();
        if (code < 100 || code > 599 || (code > 299 && code < 400)) throw new IllegalArgumentException("statusCode " + code);
        if (phrase == null || phrase.trim().isEmpty()) throw new IllegalArgumentException("reasonPhrase");
        status = code;
        reason = phrase;
    }
    public int getStatusCode() { return status; }
    public String getReasonPhrase() { return reason; }
    public void setResponseHeaders(Map<String, String> v) { check(); headers = v; }
    public Map<String, String> getResponseHeaders() { return headers; }
    public void setData(InputStream v) { check(); data = v; }
    public InputStream getData() { return data; }
}
