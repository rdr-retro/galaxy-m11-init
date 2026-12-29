package es.raul.asteroid.instalar;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import asteroid.os.Packages;
import java.util.Locale;

/** Buscar un APK por las carpetas del teléfono, ver qué es e instalarlo. */
public final class InstallActivity extends Activity {
    /** Los permisos que se enseñan; el resto se cuenta. */
    private static final int MOST_ASKS = 5;

    private final Handler main = new Handler(Looper.getMainLooper());
    private FrameLayout screen;
    private ScrollView scroll;
    private LinearLayout list;
    private TextView where;
    /** El cuadro que tapa la lista, si hay alguno. */
    private View panel;
    /** Vacía: se elige entre la memoria y la tarjeta. */
    private String folder = "";
    private String[] places = {};
    /** Hay un trabajo en marcha y no se puede cerrar el cuadro. */
    private boolean busy;
    private float dp;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        dp = getResources().getDisplayMetrics().density;
        screen = new FrameLayout(this);
        screen.setBackgroundColor(getColor(R.color.back));
        screen.setOnApplyWindowInsetsListener((v, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            return WindowInsets.CONSUMED;
        });
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        TextView title = text(getString(R.string.app_name), 28, R.color.text);
        title.setPadding(px(24), px(28), px(24), px(4));
        root.addView(title);
        where = text("", 15, R.color.faint);
        where.setSingleLine(true);
        where.setEllipsize(TextUtils.TruncateAt.START);
        where.setPadding(px(24), 0, px(24), px(14));
        root.addView(where);
        list = new LinearLayout(this);
        list.setOrientation(LinearLayout.VERTICAL);
        scroll = new ScrollView(this);
        scroll.addView(list);
        root.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1));
        screen.addView(root, new FrameLayout.LayoutParams(-1, -1));
        setContentView(screen);
    }

    @Override
    protected void onResume() {
        super.onResume();
        // La tarjeta puede haberse puesto o quitado mientras tanto.
        places = Packages.places();
        if (places.length == 1 && folder.isEmpty()) folder = places[0];
        if (!folder.isEmpty() && Packages.list(folder) == null) folder = places.length == 1 ? places[0] : "";
        if (panel == null) fill();
    }

    private void go(String next) {
        folder = next;
        fill();
        scroll.scrollTo(0, 0);
    }

    private void fill() {
        list.removeAllViews();
        if (folder.isEmpty()) {
            where.setText(R.string.hint);
            for (String place : places) row(GlyphView.FOLDER, name(place), getString(R.string.folder), () -> go(place));
            return;
        }
        where.setText(shown(folder));
        if (parent() != null) row(GlyphView.UP, getString(R.string.up), "", () -> go(parent()));
        String[] found = Packages.list(folder);
        for (String entry : found == null ? new String[0] : found) {
            String[] part = entry.split("\t", 3);
            String path = folder + "/" + part[2];
            if (part[0].equals("d")) row(GlyphView.FOLDER, part[2], getString(R.string.folder), () -> go(path));
            else row(GlyphView.APP, part[2], size(Long.parseLong(part[1])), () -> look(path, part[2]));
        }
        if (found == null || found.length == 0) {
            TextView nothing = text(getString(found == null ? R.string.unreadable : R.string.empty), 16, R.color.faint);
            nothing.setPadding(px(24), px(16), px(24), px(16));
            list.addView(nothing);
        }
    }

    /** La carpeta de arriba, o nulo si no hay a dónde subir. */
    private String parent() {
        for (String place : places) if (place.equals(folder)) return places.length > 1 ? "" : null;
        return folder.substring(0, Math.max(0, folder.lastIndexOf('/')));
    }

    private String name(String place) { return getString(place.equals(places[0]) ? R.string.memory : R.string.card); }

    private String shown(String path) {
        for (String place : places) if (path.equals(place) || path.startsWith(place + "/")) return name(place) + path.substring(place.length()).replace("/", " / ");
        return path;
    }

    private void row(int glyph, String title, String note, Runnable action) {
        LinearLayout line = new LinearLayout(this);
        line.setGravity(Gravity.CENTER_VERTICAL);
        line.setPadding(px(16), 0, px(20), 0);
        line.setBackground(shape(R.color.card, 20));
        boolean app = glyph == GlyphView.APP;
        line.addView(new GlyphView(this, glyph, getColor(app ? R.color.accent : R.color.back), getColor(app ? R.color.card : R.color.faint)),
            new LinearLayout.LayoutParams(px(40), px(40)));
        LinearLayout words = new LinearLayout(this);
        words.setOrientation(LinearLayout.VERTICAL);
        words.setPadding(px(16), 0, 0, 0);
        TextView name = text(title, 17, R.color.text);
        name.setSingleLine(true);
        name.setEllipsize(TextUtils.TruncateAt.MIDDLE);
        words.addView(name);
        if (!note.isEmpty()) words.addView(text(note, 14, R.color.faint));
        line.addView(words, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        line.setOnClickListener(v -> { if (panel == null) action.run(); });
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, px(72));
        p.setMargins(px(16), 0, px(16), px(6));
        list.addView(line, p);
    }

    /** Abrir un APK grande tarda: se hace aparte y se avisa. */
    private void look(String path, String file) {
        waiting(file, R.string.looking);
        new Thread(() -> {
            String[] app = Packages.read(path);
            Bitmap icon = app == null ? null : Packages.icon(path);
            main.post(() -> {
                busy = false;
                if (isFinishing()) return;
                if (app == null) message(file, null, getString(R.string.broken), R.color.bad, null);
                else offer(path, app, icon);
            });
        }).start();
    }

    private void offer(String path, String[] app, Bitmap icon) {
        LinearLayout box = box(app[1], icon, getString(R.string.version, app[2]));
        if (!app[3].isEmpty()) note(box, getString(R.string.update), R.color.accent);
        int asks = app.length - 4;
        StringBuilder all = new StringBuilder(getString(asks == 0 ? R.string.asks_none : R.string.asks));
        for (int i = 0; i < Math.min(asks, MOST_ASKS); i++) all.append("\n•  ").append(app[4 + i]);
        if (asks > MOST_ASKS) all.append("\n+ ").append(asks - MOST_ASKS);
        note(box, all.toString(), R.color.faint);
        buttons(box, R.string.cancel, this::close, R.string.install, () -> install(path, app, icon));
        show(box);
    }

    private void install(String path, String[] app, Bitmap icon) {
        LinearLayout box = box(app[1], icon, getString(R.string.version, app[2]));
        note(box, getString(R.string.installing), R.color.accent);
        show(box);
        busy = true;
        // Primero que se vea el aviso.
        main.postDelayed(() -> new Thread(() -> {
            String result = Packages.install(path);
            main.post(() -> {
                busy = false;
                if (isFinishing()) return;
                if (result.startsWith("!")) {
                    message(app[1], icon, getString(R.string.failed) + ": " + result.substring(1), R.color.bad, null);
                    return;
                }
                message(app[1], icon, getString(R.string.done), R.color.accent, getPackageManager().getLaunchIntentForPackage(result));
            });
        }).start(), 80);
    }

    private void waiting(String title, int text) {
        LinearLayout box = box(title, null, "");
        note(box, getString(text), R.color.faint);
        show(box);
        busy = true;
    }

    private void message(String title, Bitmap icon, String text, int color, Intent open) {
        LinearLayout box = box(title, icon, "");
        note(box, text, color);
        if (open == null) buttons(box, 0, null, R.string.ready, this::close);
        else buttons(box, R.string.ready, this::close, R.string.open, () -> { close(); startActivity(open); });
        show(box);
    }

    private LinearLayout box(String title, Bitmap icon, String under) {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(px(24), px(22), px(24), px(14));
        box.setBackground(shape(R.color.card, 28));
        box.setClickable(true);
        LinearLayout head = new LinearLayout(this);
        head.setGravity(Gravity.CENTER_VERTICAL);
        if (icon != null) {
            ImageView picture = new ImageView(this);
            picture.setImageBitmap(icon);
            picture.setScaleType(ImageView.ScaleType.FIT_CENTER);
            LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(px(48), px(48));
            p.setMargins(0, 0, px(16), 0);
            head.addView(picture, p);
        }
        LinearLayout words = new LinearLayout(this);
        words.setOrientation(LinearLayout.VERTICAL);
        TextView name = text(title, 21, R.color.text);
        name.setMaxLines(2);
        name.setEllipsize(TextUtils.TruncateAt.END);
        words.addView(name);
        if (!under.isEmpty()) words.addView(text(under, 14, R.color.faint));
        head.addView(words, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        box.addView(head);
        return box;
    }

    private void note(LinearLayout box, String words, int color) {
        TextView t = text(words, 16, color);
        t.setPadding(0, px(14), 0, 0);
        box.addView(t);
    }

    private void buttons(LinearLayout box, int first, Runnable firstAction, int second, Runnable secondAction) {
        LinearLayout line = new LinearLayout(this);
        line.setPadding(0, px(12), 0, 0);
        if (first != 0) line.addView(button(first, firstAction), new LinearLayout.LayoutParams(0, px(48), 1));
        line.addView(button(second, secondAction), new LinearLayout.LayoutParams(0, px(48), 1));
        box.addView(line);
    }

    private TextView button(int label, Runnable action) {
        TextView b = text(getString(label), 16, R.color.accent);
        b.setGravity(Gravity.CENTER);
        b.setOnClickListener(v -> action.run());
        return b;
    }

    private void show(LinearLayout box) {
        close();
        FrameLayout shade = new FrameLayout(this);
        shade.setBackgroundColor(0x80000000);
        shade.setOnClickListener(v -> { if (!busy) close(); });
        FrameLayout.LayoutParams place = new FrameLayout.LayoutParams(-1, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER_VERTICAL);
        place.setMargins(px(24), 0, px(24), 0);
        shade.addView(box, place);
        panel = shade;
        screen.addView(shade, new FrameLayout.LayoutParams(-1, -1));
    }

    private void close() {
        if (panel == null) return;
        screen.removeView(panel);
        panel = null;
    }

    @Override
    public void onBackPressed() {
        if (busy) return;
        if (panel != null) close();
        else if (!folder.isEmpty() && parent() != null) go(parent());
        else super.onBackPressed();
    }

    private static String size(long bytes) {
        if (bytes < 1024 * 1024) return Math.max(1, bytes / 1024) + " KB";
        return String.format(Locale.getDefault(), "%.1f MB", bytes / 1048576f);
    }

    private TextView text(String text, int size, int color) {
        TextView v = new TextView(this);
        v.setText(text);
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
