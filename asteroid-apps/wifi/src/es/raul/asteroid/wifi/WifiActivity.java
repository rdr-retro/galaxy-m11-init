package es.raul.asteroid.wifi;

import android.app.Activity;
import android.graphics.drawable.GradientDrawable;
import android.net.wifi.ScanResult;
import android.net.wifi.SupplicantState;
import android.net.wifi.WifiConfiguration;
import android.net.wifi.WifiInfo;
import android.net.wifi.WifiManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** Encender el Wi-Fi, ver las redes y conectarse a una. */
@SuppressWarnings("deprecation")
public final class WifiActivity extends Activity {
    private static final long REFRESH_MS = 1000;
    private static final int SCAN_EVERY = 15;

    /** Lo que se enseña de una red. */
    private record Row(String ssid, int level, boolean secured, WifiConfiguration saved, String note, int color) {
        /** Para saber si hay que volver a pintarla. */
        String key() { return ssid + '\n' + level + secured + (saved == null ? -1 : saved.networkId) + note; }
    }

    private final Handler clock = new Handler(Looper.getMainLooper());
    private final Runnable tick = this::tick;
    private WifiManager wifi;
    private FrameLayout screen;
    /** El cuadro que tapa la lista, si hay alguno. */
    private View panel;
    private PowerView power;
    private LinearLayout list;
    private TextView message;
    private String painted = "";
    private int turns;
    private float dp;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        wifi = getSystemService(WifiManager.class);
        dp = getResources().getDisplayMetrics().density;
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        screen = new FrameLayout(this);
        screen.setBackgroundColor(getColor(R.color.back));
        screen.setOnApplyWindowInsetsListener((v, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.ime());
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            return WindowInsets.CONSUMED;
        });
        TextView title = text(getString(R.string.app_name), 28, R.color.text);
        title.setPadding(px(24), px(28), px(24), px(16));
        root.addView(title);

        LinearLayout use = new LinearLayout(this);
        use.setGravity(Gravity.CENTER_VERTICAL);
        use.setPadding(px(20), 0, px(20), 0);
        use.setBackground(shape(R.color.card, 20));
        use.addView(text(getString(R.string.use), 18, R.color.text), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        power = new PowerView(this, getColor(R.color.accent), getColor(R.color.faint), getColor(R.color.card));
        use.addView(power, new LinearLayout.LayoutParams(px(52), px(32)));
        use.setOnClickListener(v -> {
            power.set(!power.on());
            wifi.setWifiEnabled(power.on());
            turns = 1;
        });
        root.addView(use, margins(px(64)));

        message = text("", 16, R.color.faint);
        message.setPadding(px(24), px(16), px(24), px(16));
        root.addView(message);

        list = new LinearLayout(this);
        list.setOrientation(LinearLayout.VERTICAL);
        ScrollView scroll = new ScrollView(this);
        scroll.addView(list);
        root.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1));
        screen.addView(root, new FrameLayout.LayoutParams(-1, -1));
        setContentView(screen);
    }

    @Override
    protected void onResume() {
        super.onResume();
        turns = 0;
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
        int state = wifi.getWifiState();
        boolean on = state == WifiManager.WIFI_STATE_ENABLED;
        // Recién pulsado, el sistema tarda un momento en cambiar.
        if (turns == 0 || turns > 3) power.set(on);
        if (on && turns % SCAN_EVERY == 0) wifi.startScan();
        turns++;

        List<Row> rows = on ? rows() : new ArrayList<>();
        int text = state == WifiManager.WIFI_STATE_UNKNOWN ? R.string.none : on ? R.string.searching : R.string.off;
        message.setText(text);
        message.setVisibility(rows.isEmpty() ? View.VISIBLE : View.GONE);
        StringBuilder now = new StringBuilder();
        for (Row row : rows) now.append(row.key()).append('\n');
        if (now.toString().equals(painted)) return;
        painted = now.toString();
        list.removeAllViews();
        for (Row row : rows) list.addView(view(row), margins(px(72)));
    }

    /** La conectada primero; las demás, como las da el sistema: por señal. */
    private List<Row> rows() {
        Map<String, WifiConfiguration> saved = new HashMap<>();
        for (WifiConfiguration c : wifi.getConfiguredNetworks()) saved.put(plain(c.SSID), c);
        WifiInfo info = wifi.getConnectionInfo();
        String current = info == null ? "" : plain(info.getSSID());
        boolean up = info != null && info.getSupplicantState() == SupplicantState.COMPLETED;
        List<Row> rows = new ArrayList<>();
        for (ScanResult found : wifi.getScanResults()) {
            boolean secured = found.capabilities.contains("WPA") || found.capabilities.contains("WEP");
            WifiConfiguration known = saved.get(found.SSID);
            boolean mine = found.SSID.equals(current);
            String note = getString(secured ? R.string.secured : R.string.open);
            int color = R.color.faint;
            if (mine) {
                note = up ? getString(R.string.connected) + " · " + address(info.getIpAddress()) : getString(R.string.connecting);
                color = R.color.accent;
            } else if (known != null && known.status == WifiConfiguration.Status.DISABLED) {
                note = getString(R.string.wrong);
                color = R.color.bad;
                known = null;
            } else if (known != null) {
                note = getString(R.string.saved);
            }
            Row row = new Row(found.SSID, WifiManager.calculateSignalLevel(found.level, 5), secured, known, note, color);
            rows.add(mine ? 0 : rows.size(), row);
        }
        return rows;
    }

    private View view(Row row) {
        LinearLayout line = new LinearLayout(this);
        line.setGravity(Gravity.CENTER_VERTICAL);
        line.setPadding(px(20), 0, px(20), 0);
        line.setBackground(shape(R.color.card, 20));
        SignalView signal = new SignalView(this, row.level, getColor(R.color.text));
        line.addView(signal, new LinearLayout.LayoutParams(px(24), px(24)));
        LinearLayout words = new LinearLayout(this);
        words.setOrientation(LinearLayout.VERTICAL);
        words.setPadding(px(20), 0, 0, 0);
        TextView name = text(row.ssid, 17, R.color.text);
        name.setSingleLine(true);
        words.addView(name);
        words.addView(text(row.note, 14, row.color));
        line.addView(words, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        line.setOnClickListener(v -> choose(row));
        return line;
    }

    private void choose(Row row) {
        if (row.saved != null) {
            int id = row.saved.networkId;
            show(row.ssid, null, R.string.forget, () -> wifi.removeNetwork(id), () -> connect(id));
        } else if (row.secured) {
            askPassword(row.ssid);
        } else {
            join(row.ssid, null);
        }
    }

    private void askPassword(String ssid) {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        EditText password = new EditText(this);
        password.setSingleLine(true);
        password.setHint(R.string.password);
        password.setTextSize(18);
        password.setTextColor(getColor(R.color.text));
        password.setHintTextColor(getColor(R.color.faint));
        password.setBackground(shape(R.color.back, 12));
        password.setPadding(px(16), 0, px(16), 0);
        password.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        box.addView(password, new LinearLayout.LayoutParams(-1, px(52)));
        TextView hint = text(getString(R.string.show), 15, R.color.accent);
        hint.setGravity(Gravity.CENTER_VERTICAL);
        hint.setPadding(px(4), 0, 0, 0);
        hint.setOnClickListener(v -> {
            password.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD);
            password.setSelection(password.length());
            hint.setText("");
        });
        box.addView(hint, new LinearLayout.LayoutParams(-1, px(44)));
        show(ssid, box, R.string.cancel, () -> { }, () -> {
            String typed = password.getText().toString();
            // Con una clave corta el cuadro sigue abierto.
            if (typed.length() >= 8) {
                join(ssid, typed);
                return;
            }
            askPassword(ssid);
            toast(R.string.too_short);
        });
        password.requestFocus();
        getSystemService(InputMethodManager.class).showSoftInput(password, 0);
    }

    private void toast(int text) {
        android.widget.Toast.makeText(this, text, android.widget.Toast.LENGTH_SHORT).show();
    }

    /** Un cuadro sobre la lista con su contenido y dos botones; los dos lo cierran. */
    private void show(String title, View content, int second, Runnable secondAction, Runnable connect) {
        close();
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(px(24), px(22), px(24), px(14));
        box.setBackground(shape(R.color.card, 28));
        box.setClickable(true);
        TextView name = text(title, 21, R.color.text);
        name.setSingleLine(true);
        name.setPadding(0, 0, 0, px(16));
        box.addView(name);
        if (content != null) box.addView(content);
        LinearLayout buttons = new LinearLayout(this);
        buttons.addView(button(second, secondAction), new LinearLayout.LayoutParams(0, px(48), 1));
        buttons.addView(button(R.string.connect, connect), new LinearLayout.LayoutParams(0, px(48), 1));
        box.addView(buttons);
        FrameLayout shade = new FrameLayout(this);
        shade.setBackgroundColor(0x80000000);
        shade.setOnClickListener(v -> close());
        FrameLayout.LayoutParams place = new FrameLayout.LayoutParams(-1, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP);
        place.setMargins(px(24), px(120), px(24), 0);
        shade.addView(box, place);
        panel = shade;
        screen.addView(shade, new FrameLayout.LayoutParams(-1, -1));
    }

    private TextView button(int label, Runnable action) {
        TextView b = text(getString(label), 16, R.color.accent);
        b.setGravity(Gravity.CENTER);
        b.setOnClickListener(v -> {
            close();
            action.run();
            refresh();
        });
        return b;
    }

    private void close() {
        if (panel == null) return;
        getSystemService(InputMethodManager.class).hideSoftInputFromWindow(screen.getWindowToken(), 0);
        screen.removeView(panel);
        panel = null;
    }

    @Override
    public void onBackPressed() {
        if (panel != null) close(); else super.onBackPressed();
    }

    private void join(String ssid, String password) {
        WifiConfiguration network = new WifiConfiguration();
        network.SSID = '"' + ssid + '"';
        if (password != null) network.preSharedKey = '"' + password + '"';
        else network.allowedKeyManagement.set(WifiConfiguration.KeyMgmt.NONE);
        int id = wifi.addNetwork(network);
        if (id >= 0) connect(id);
    }

    private void connect(int id) {
        wifi.enableNetwork(id, true);
        refresh();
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

    private LinearLayout.LayoutParams margins(int height) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(-1, height);
        p.setMargins(px(16), 0, px(16), px(6));
        return p;
    }

    private int px(int value) { return Math.round(value * dp); }

    /** El sistema da los nombres entre comillas. */
    private static String plain(String ssid) {
        if (ssid == null) return "";
        boolean quoted = ssid.length() > 1 && ssid.startsWith("\"") && ssid.endsWith("\"");
        return quoted ? ssid.substring(1, ssid.length() - 1) : ssid;
    }

    private static String address(int ip) {
        return (ip & 255) + "." + (ip >> 8 & 255) + "." + (ip >> 16 & 255) + "." + (ip >>> 24);
    }
}
