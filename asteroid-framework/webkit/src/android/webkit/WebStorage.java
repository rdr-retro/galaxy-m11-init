package android.webkit;

import java.util.Map;

public class WebStorage {
    public interface QuotaUpdater { void updateQuota(long newQuota); }

    public static class Origin {
        private final String origin;
        private final long quota, usage;

        protected Origin(String origin, long quota, long usage) {
            this.origin = origin;
            this.quota = quota;
            this.usage = usage;
        }

        public String getOrigin() { return origin; }
        public long getQuota() { return quota; }
        public long getUsage() { return usage; }
    }

    public WebStorage() {}
    public static WebStorage getInstance() { return WebViewFactory.getProvider().getWebStorage(); }
    public void getOrigins(ValueCallback<Map> callback) {}
    public void getUsageForOrigin(String origin, ValueCallback<Long> callback) {}
    public void getQuotaForOrigin(String origin, ValueCallback<Long> callback) {}
    public void setQuotaForOrigin(String origin, long quota) {}
    public void deleteOrigin(String origin) {}
    public void deleteAllData() {}
}
