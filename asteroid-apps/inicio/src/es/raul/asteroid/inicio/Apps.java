package es.raul.asteroid.inicio;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.drawable.Drawable;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;

/** Las apps instaladas y dónde está cada icono del inicio. */
class Apps {
    static final int DOCK = -1;
    static final int COLUMNS = 4;
    private static final int PROBE = 112;
    static final int MAX_PAGES = 5;
    private static final String LOCK = "es.raul.asteroid.bloqueo";
    private static final String PHONE = "es.raul.asteroid.telefono", OLD_PHONE = "com.android.dialer";

    static class App {
        String label;
        String key;
        ComponentName component;
        ResolveInfo info;
        Bitmap icon;
        private Bitmap mSmall, mSmallOf;

        /** El icono a otra medida; se rehace solo si cambia. */
        Bitmap scaled(Bitmap from, int size) {
            if (mSmallOf != from || mSmall.getWidth() != size) {
                mSmall = Bitmap.createScaledBitmap(from, size, size, true);
                mSmallOf = from;
            }
            return mSmall;
        }
    }

    static class Item {
        String component;
        int page;
        int cell;
        App app;
    }

    final ArrayList<App> all = new ArrayList<App>();
    final ArrayList<Item> items = new ArrayList<Item>();

    private final Context mContext;
    private final PackageManager mPackages;
    private final SharedPreferences mPrefs;
    private final HashMap<String, Bitmap> mIcons = new HashMap<String, Bitmap>();
    private String mSeen = "";

    Apps(Context context) {
        mContext = context;
        mPackages = context.getPackageManager();
        mPrefs = context.getSharedPreferences("inicio", Context.MODE_PRIVATE);
    }

    /** Relee las apps instaladas. Dice si algo ha cambiado. */
    boolean load(int rows) {
        final Intent main = new Intent(Intent.ACTION_MAIN);
        main.addCategory(Intent.CATEGORY_LAUNCHER);
        final List<ResolveInfo> found = mPackages.queryIntentActivities(main, 0);
        final StringBuilder seen = new StringBuilder();
        for (int i = 0; i < found.size(); i++) {
            seen.append(found.get(i).activityInfo.packageName).append('/').append(found.get(i).activityInfo.name).append('\n');
        }
        final String now = seen.toString();
        if (now.equals(mSeen)) return false;
        mSeen = now;
        all.clear();
        for (int i = 0; i < found.size(); i++) {
            final ResolveInfo info = found.get(i);
            final String pkg = info.activityInfo.packageName;
            if (pkg.equals(LOCK) || pkg.equals(mContext.getPackageName())) continue;
            // El nuestro ocupa el sitio del que traía Android.
            if (pkg.equals(OLD_PHONE) && now.contains(PHONE + "/")) continue;
            final App app = new App();
            app.info = info;
            app.component = new ComponentName(pkg, info.activityInfo.name);
            final CharSequence label = info.loadLabel(mPackages);
            app.label = label == null || label.length() == 0 ? pkg : label.toString();
            app.key = plain(app.label);
            // En orden alfabético desde el principio: son pocas.
            int at = 0;
            while (at < all.size() && all.get(at).key.compareTo(app.key) <= 0) at++;
            all.add(at, app);
        }
        readItems(rows);
        return true;
    }

    /** Minúsculas y sin tildes, para ordenar y buscar. */
    static String plain(String text) {
        final String from = "áàäâéèëêíìïîóòöôúùüûñç";
        final String to = "aaaaeeeeiiiioooouuuunc";
        final String low = text.toLowerCase();
        final StringBuilder out = new StringBuilder();
        for (int i = 0; i < low.length(); i++) {
            final char c = low.charAt(i);
            final int at = from.indexOf(c);
            out.append(at >= 0 ? to.charAt(at) : c);
        }
        return out.toString();
    }

    App find(String component) {
        for (int i = 0; i < all.size(); i++) {
            if (all.get(i).component.flattenToString().equals(component)) return all.get(i);
        }
        return null;
    }

    private App findPackage(String pkg) {
        for (int i = 0; i < all.size(); i++) {
            if (all.get(i).component.getPackageName().equals(pkg)) return all.get(i);
        }
        return null;
    }

    private void readItems(int rows) {
        items.clear();
        final String saved = mPrefs.getString("iconos", null);
        if (saved == null || saved.trim().length() == 0) {
            defaults(rows);
            return;
        }
        final String[] lines = saved.split("\n");
        for (int i = 0; i < lines.length; i++) {
            final String[] part = lines[i].split(" ");
            if (part.length != 3) continue;
            final Item item = new Item();
            item.page = Integer.parseInt(part[0]);
            item.cell = Integer.parseInt(part[1]);
            item.component = part[2];
            item.app = find(item.component);
            if (item.app == null && item.component.startsWith(OLD_PHONE + "/")) {
                item.app = findPackage(PHONE);
                if (item.app != null) item.component = item.app.component.flattenToString();
            }
            // Lo desinstalado desaparece del inicio.
            if (item.app != null) items.add(item);
        }
        // Escritorio guardado casi vacio (variante sin apps del M11):
        // rellenar con lo instalado para que se vean las apps.
        if (items.size() <= 1 && all.size() > items.size()) {
            items.clear();
            defaults(rows);
        }
    }

    /** Primer arranque: lo de siempre a mano. */
    private void defaults(int rows) {
        final String[] dock = {findPackage(PHONE) != null ? PHONE : OLD_PHONE, "com.android.messaging", "com.whatsapp", "com.android.settings"};
        final String[] page = {"com.android.contacts", "com.android.calendar", "com.android.deskclock", "com.android.gallery3d",
                "com.rdr.holo.market2", "com.android.documentsui", "com.estrongs.android.pop", "com.plhery.peekdeliverytracker"};
        int cell = 0;
        for (int i = 0; i < dock.length; i++) {
            final App app = findPackage(dock[i]);
            if (app != null) put(app, DOCK, cell++);
        }
        cell = (rows - 2) * COLUMNS;
        for (int i = 0; i < page.length; i++) {
            final App app = findPackage(page[i]);
            if (app != null) put(app, 0, cell++);
        }
        // Variante sin las apps del M11 (S3 mini): todo lo instalado
        // propio se ve en el escritorio desde el primer arranque.
        if (items.size() <= 1) {
            int at = 0;
            for (int i = 0; i < all.size(); i++) {
                final App app = all.get(i);
                boolean placed = false;
                for (int j = 0; j < items.size(); j++) if (items.get(j).app == app) placed = true;
                if (!placed) put(app, 0, at++);
            }
        }
        save();
    }

    Item put(App app, int page, int cell) {
        final Item item = new Item();
        item.app = app;
        item.component = app.component.flattenToString();
        item.page = page;
        item.cell = cell;
        items.add(item);
        return item;
    }

    Item at(int page, int cell) {
        for (int i = 0; i < items.size(); i++) {
            final Item it = items.get(i);
            if (it.page == page && it.cell == cell) return it;
        }
        return null;
    }

    int rowsUsed() {
        int last = -1;
        for (int i = 0; i < items.size(); i++) if (items.get(i).page != DOCK) last = Math.max(last, items.get(i).cell);
        return last / COLUMNS + 1;
    }

    int pages() {
        int last = 0;
        for (int i = 0; i < items.size(); i++) last = Math.max(last, items.get(i).page);
        return last + 1;
    }

    /** Primer hueco del inicio; si no hay, en una página nueva. */
    boolean addToHome(App app, int page, int rows) {
        for (int p = page; p < MAX_PAGES; p++) {
            for (int c = 0; c < rows * COLUMNS; c++) {
                if (at(p, c) == null) {
                    put(app, p, c);
                    save();
                    return true;
                }
            }
        }
        return false;
    }

    /** Quita las páginas que se han quedado vacías por el medio. */
    void compact() {
        for (int p = pages() - 1; p >= 0; p--) {
            boolean empty = true;
            for (int i = 0; i < items.size(); i++) empty &= items.get(i).page != p;
            if (!empty) continue;
            for (int i = 0; i < items.size(); i++) if (items.get(i).page > p) items.get(i).page--;
        }
    }

    void save() {
        final StringBuilder out = new StringBuilder();
        for (int i = 0; i < items.size(); i++) {
            final Item it = items.get(i);
            out.append(it.page).append(' ').append(it.cell).append(' ').append(it.component).append('\n');
        }
        mPrefs.edit().putString("iconos", out.toString()).apply();
    }

    void forgetIcons() {
        mIcons.clear();
        for (int i = 0; i < all.size(); i++) all.get(i).icon = null;
    }

    /**
     * Icono redondo como los de Android 17. Los que llenan su cuadro se
     * recortan; los antiguos, con transparencias, van sobre un plato.
     */
    Bitmap icon(App app, int size, int plate, int plateAccent) {
        if (app.icon != null && app.icon.getWidth() == size) return app.icon;
        final String key = app.component.flattenToString();
        Bitmap out = mIcons.get(key);
        if (out == null || out.getWidth() != size) {
            out = draw(app.info.loadIcon(mPackages), size, plate, plateAccent);
            mIcons.put(key, out);
        }
        app.icon = out;
        return out;
    }

    private static Bitmap draw(Drawable icon, int size, int plate, int plateAccent) {
        // La forma se decide siempre a la misma medida: no cambia al escalar.
        final Bitmap raw = Bitmap.createBitmap(PROBE, PROBE, Bitmap.Config.ARGB_8888);
        icon.setBounds(0, 0, PROBE, PROBE);
        icon.draw(new Canvas(raw));
        final int edge = PROBE / 16;
        final int half = PROBE / 2;
        final boolean full = solid(raw, edge, half) && solid(raw, PROBE - 1 - edge, half)
                && solid(raw, half, edge) && solid(raw, half, PROBE - 1 - edge);
        final int mid = size / 2;
        final Bitmap out = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888);
        final Canvas canvas = new Canvas(out);
        final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
        if (full) {
            final Path circle = new Path();
            circle.addCircle(mid, mid, mid, Path.Direction.CW);
            canvas.save();
            canvas.clipPath(circle);
            // Un poco mayor: las esquinas redondeadas quedan fuera.
            final int grow = size / 14;
            icon.setBounds(-grow, -grow, size + grow, size + grow);
            icon.draw(canvas);
            canvas.restore();
        } else {
            paint.setColor(pale(raw, PROBE) ? plateAccent : plate);
            canvas.drawCircle(mid, mid, mid, paint);
            final int in = size * 19 / 100;
            icon.setBounds(in, in, size - in, size - in);
            icon.draw(canvas);
        }
        return out;
    }

    private static boolean solid(Bitmap b, int x, int y) {
        return Color.alpha(b.getPixel(x, y)) > 200;
    }

    /** Icono casi blanco: sobre un plato claro no se vería. */
    private static boolean pale(Bitmap b, int size) {
        int seen = 0;
        int light = 0;
        final int step = Math.max(1, size / 12);
        for (int y = step / 2; y < size; y += step) {
            for (int x = step / 2; x < size; x += step) {
                final int c = b.getPixel(x, y);
                if (Color.alpha(c) < 128) continue;
                seen++;
                if (Color.red(c) + Color.green(c) + Color.blue(c) > 640) light++;
            }
        }
        return seen > 0 && light * 10 > seen * 6;
    }
}
