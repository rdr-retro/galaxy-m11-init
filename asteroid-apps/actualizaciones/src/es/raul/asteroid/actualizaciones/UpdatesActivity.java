package es.raul.asteroid.actualizaciones;

import android.app.Activity;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import asteroid.os.Updates;
import java.util.Locale;

/** Buscar una versión nueva de ASTEROID, descargarla y reiniciar con ella. */
public final class UpdatesActivity extends Activity {
    private static final long REFRESH_MS = 400;

    private final Handler clock = new Handler(Looper.getMainLooper());
    private final Runnable tick = this::tick;
    private TextView installed;
    private TextView title;
    private TextView detail;
    private TextView notes;
    private BarView bar;
    private TextView button;
    private String painted = "";
    private Runnable action = () -> { };
    private float dp;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        dp = getResources().getDisplayMetrics().density;
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(getColor(R.color.back));
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            return WindowInsets.CONSUMED;
        });
        TextView name = text(28, R.color.text);
        name.setText(R.string.app_name);
        name.setPadding(px(24), px(28), px(24), px(16));
        root.addView(name);

        LinearLayout body = new LinearLayout(this);
        body.setOrientation(LinearLayout.VERTICAL);

        LinearLayout about = card(body);
        installed = text(20, R.color.text);
        installed.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        about.addView(installed);
        TextView motto = text(15, R.color.accent);
        motto.setText(R.string.motto);
        motto.setPadding(0, px(6), 0, 0);
        about.addView(motto);

        LinearLayout status = card(body);
        title = text(18, R.color.text);
        status.addView(title);
        detail = text(15, R.color.faint);
        detail.setPadding(0, px(6), 0, 0);
        status.addView(detail);
        bar = new BarView(this, getColor(R.color.back), getColor(R.color.accent));
        LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(-1, px(8));
        place.setMargins(0, px(16), 0, 0);
        status.addView(bar, place);
        notes = text(15, R.color.text);
        notes.setPadding(0, px(16), 0, 0);
        notes.setLineSpacing(px(3), 1);
        status.addView(notes);

        ScrollView scroll = new ScrollView(this);
        scroll.addView(body);
        root.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1));

        button = text(17, R.color.back);
        button.setGravity(Gravity.CENTER);
        button.setBackground(shape(R.color.accent, 28));
        button.setOnClickListener(v -> {
            action.run();
            refresh();
        });
        LinearLayout.LayoutParams low = new LinearLayout.LayoutParams(-1, px(56));
        low.setMargins(px(24), px(12), px(24), px(20));
        root.addView(button, low);
        setContentView(root);
        refresh();
    }

    @Override
    protected void onResume() {
        super.onResume();
        tick();
    }

    @Override
    protected void onPause() {
        clock.removeCallbacks(tick);
        super.onPause();
    }

    private void tick() {
        clock.removeCallbacks(tick);
        refresh();
        clock.postDelayed(tick, REFRESH_MS);
    }

    private void refresh() {
        String now = Updates.state();
        if (now.equals(painted)) return;
        painted = now;
        // El orden lo pone crates/vm/src/update.rs.
        String[] s = now.split("\n", 7);
        int retired = Integer.parseInt(s[2]), version = Integer.parseInt(s[3]);
        long done = Long.parseLong(s[4]), total = Long.parseLong(s[5]);
        installed.setText(getString(R.string.installed, Integer.parseInt(s[1])));
        switch (s[0]) {
            case "idle" -> show(getString(R.string.app_name), getString(retired > 0 ? R.string.retired : R.string.idle, retired), R.string.check, Updates::check);
            case "checking" -> show(getString(R.string.checking), "", 0, null);
            case "current" -> show(getString(R.string.current), "", R.string.check, Updates::check);
            case "found" -> show(getString(R.string.found, version), getString(R.string.size, megas(total)), R.string.download, Updates::download);
            case "downloading" -> show(getString(R.string.downloading, version),
                getString(R.string.progress, megas(done), megas(total)) + "\n" + getString(R.string.keep), 0, null);
            case "ready" -> show(getString(R.string.ready, version), getString(R.string.restart_hint), R.string.restart, Updates::restart);
            case "failed" -> show(getString(R.string.failed), s[6], R.string.again, Updates::check);
            default -> show(getString(R.string.none), "", 0, null);
        }
        boolean loading = s[0].equals("downloading");
        bar.setVisibility(loading ? View.VISIBLE : View.GONE);
        if (loading && total > 0) bar.set((float) done / total);
        boolean news = s[0].equals("found") && !s[6].isEmpty();
        notes.setVisibility(news ? View.VISIBLE : View.GONE);
        if (news) notes.setText(s[6]);
    }

    private void show(String head, String text, int label, Runnable press) {
        title.setText(head);
        detail.setText(text);
        detail.setVisibility(text.isEmpty() ? View.GONE : View.VISIBLE);
        button.setVisibility(press == null ? View.INVISIBLE : View.VISIBLE);
        if (press != null) button.setText(label);
        action = press == null ? () -> { } : press;
    }

    private static String megas(long bytes) { return String.format(Locale.getDefault(), "%.1f", bytes / 1048576.0); }

    private LinearLayout card(LinearLayout parent) {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setPadding(px(20), px(20), px(20), px(20));
        c.setBackground(shape(R.color.card, 24));
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, ViewGroup.LayoutParams.WRAP_CONTENT);
        p.setMargins(px(16), 0, px(16), px(10));
        parent.addView(c, p);
        return c;
    }

    private TextView text(int size, int color) {
        TextView v = new TextView(this);
        v.setTextSize(size);
        v.setTextColor(getColor(color));
        return v;
    }

    private GradientDrawable shape(int color, int corner) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(getColor(color));
        d.setCornerRadius(corner * dp);
        return d;
    }

    private int px(int value) { return Math.round(value * dp); }
}
