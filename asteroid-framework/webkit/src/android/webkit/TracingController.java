package android.webkit;

import java.io.OutputStream;
import java.util.concurrent.Executor;

public abstract class TracingController {
    public TracingController() {}
    public static TracingController getInstance() { return WebViewFactory.getProvider().getTracingController(); }
    public abstract void start(TracingConfig config);
    public abstract boolean stop(OutputStream out, Executor executor);
    public abstract boolean isTracing();
}
