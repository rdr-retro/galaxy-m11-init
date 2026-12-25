package android.webkit;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.List;

public class TracingConfig {
    public static final int CATEGORIES_NONE = 0;
    public static final int CATEGORIES_ALL = 1;
    public static final int CATEGORIES_ANDROID_WEBVIEW = 2;
    public static final int CATEGORIES_WEB_DEVELOPER = 4;
    public static final int CATEGORIES_INPUT_LATENCY = 8;
    public static final int CATEGORIES_RENDERING = 16;
    public static final int CATEGORIES_JAVASCRIPT_AND_RENDERING = 32;
    public static final int CATEGORIES_FRAME_VIEWER = 64;
    public static final int RECORD_UNTIL_FULL = 0;
    public static final int RECORD_CONTINUOUSLY = 1;

    private final int predefined, mode;
    private final List<String> custom;

    private TracingConfig(int predefined, List<String> custom, int mode) {
        this.predefined = predefined;
        this.custom = custom;
        this.mode = mode;
    }

    public int getPredefinedCategories() { return predefined; }
    public List<String> getCustomIncludedCategories() { return custom; }
    public int getTracingMode() { return mode; }

    public static class Builder {
        private int predefined, mode = RECORD_CONTINUOUSLY;
        private final List<String> custom = new ArrayList<>();

        public Builder() {}
        public TracingConfig build() { return new TracingConfig(predefined, custom, mode); }
        public Builder addCategories(int... sets) { for (int s : sets) predefined |= s; return this; }
        public Builder addCategories(String... names) { custom.addAll(Arrays.asList(names)); return this; }
        public Builder addCategories(Collection<String> names) { custom.addAll(names); return this; }
        public Builder setTracingMode(int v) { mode = v; return this; }
    }
}
