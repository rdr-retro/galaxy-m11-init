package es.raul.asteroid.telefono;

import android.app.Activity;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.provider.CallLog;
import android.provider.ContactsContract;
import android.telecom.TelecomManager;
import android.telephony.TelephonyManager;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.text.DateFormat;
import java.util.Calendar;
import java.util.Date;
import java.util.HashMap;
import java.util.Map;

/** Marcar un número y ver las últimas llamadas. */
public final class PhoneActivity extends Activity {
    private static final String[] KEYS = { "1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#" };
    private static final String[] LETTERS = { "", "ABC", "DEF", "GHI", "JKL", "MNO", "PQRS", "TUV", "WXYZ", "", "+", "" };
    private static final int MOST = 40, SHOWN = 100;

    private final StringBuilder typed = new StringBuilder();
    private final Runnable check = this::check;
    private final Map<String, String> names = new HashMap<>();
    private float dp;
    private View keypad, recent;
    private LinearLayout list;
    private TextView number, message;
    private Pill erase;
    private Tab keypadTab, recentTab;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        dp = getResources().getDisplayMetrics().density;
        LinearLayout root = column();
        root.setBackgroundColor(getColor(R.color.back));
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            return WindowInsets.CONSUMED;
        });
        FrameLayout pages = new FrameLayout(this);
        pages.addView(keypad = keypad(), new FrameLayout.LayoutParams(-1, -1));
        pages.addView(recent = recent(), new FrameLayout.LayoutParams(-1, -1));
        root.addView(pages, new LinearLayout.LayoutParams(-1, 0, 1));

        LinearLayout nav = new LinearLayout(this);
        nav.setBackgroundColor(getColor(R.color.nav));
        keypadTab = new Tab(nav, R.drawable.ic_keypad, R.string.keypad, false);
        recentTab = new Tab(nav, R.drawable.ic_recent, R.string.recent, true);
        root.addView(nav, new LinearLayout.LayoutParams(-1, px(76)));
        setContentView(root);
        if (state != null) typed.append(state.getString("typed", ""));
        show(state != null && state.getBoolean("recent"));
        take(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        take(intent);
    }

    /** El número que trae otra app se enseña; no se marca solo. */
    private void take(Intent intent) {
        Uri data = intent == null ? null : intent.getData();
        if (data != null && "tel".equals(data.getScheme())) {
            typed.setLength(0);
            String text = data.getSchemeSpecificPart();
            for (int i = 0; i < text.length() && typed.length() < MOST; i++) {
                if ("0123456789*#+".indexOf(text.charAt(i)) >= 0) typed.append(text.charAt(i));
            }
            show(false);
        }
        refresh();
    }

    @Override
    protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        out.putString("typed", typed.toString());
        out.putBoolean("recent", recent.getVisibility() == View.VISIBLE);
    }

    @Override
    protected void onResume() {
        super.onResume();
        message.setText("");
        fill();
    }

    @Override
    protected void onPause() {
        message.removeCallbacks(check);
        super.onPause();
    }

    // ---- Teclado ----

    private View keypad() {
        LinearLayout page = column();
        page.setPadding(px(28), 0, px(28), px(16));
        page.addView(new View(this), new LinearLayout.LayoutParams(-1, 0, 1));
        number = text("", 40, R.color.text);
        number.setGravity(Gravity.CENTER);
        number.setSingleLine(true);
        page.addView(number, new LinearLayout.LayoutParams(-1, px(60)));
        message = text("", 15, R.color.faint);
        message.setGravity(Gravity.CENTER);
        page.addView(message, new LinearLayout.LayoutParams(-1, px(40)));

        int ink = getColor(R.color.text), faint = getColor(R.color.faint), back = getColor(R.color.key);
        LinearLayout row = null;
        for (int i = 0; i < KEYS.length; i++) {
            if (i % 3 == 0) page.addView(row = new LinearLayout(this), new LinearLayout.LayoutParams(-1, px(80)));
            String key = KEYS[i];
            row.addView(new Pill(this, back, ink, faint, held -> press(key, held)).key(key, LETTERS[i]), cell(1));
        }
        page.addView(row = new LinearLayout(this), new LinearLayout.LayoutParams(-1, px(80)));
        row.addView(new View(this), cell(1));
        row.addView(new Pill(this, getColor(R.color.call), 0xFFFFFFFF, faint, held -> { if (!held) call(typed.toString()); })
                .icon(R.drawable.ic_call, R.string.call), cell(1));
        erase = new Pill(this, 0, ink, faint, this::erase).icon(R.drawable.ic_erase, R.string.erase);
        row.addView(erase, cell(1));
        return page;
    }

    private LinearLayout.LayoutParams cell(float weight) {
        LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(0, -1, weight);
        at.setMargins(px(5), px(5), px(5), px(5));
        return at;
    }

    private void press(String key, boolean held) {
        if (typed.length() >= MOST || held && !key.equals("0")) return;
        typed.append(held ? "+" : key);
        refresh();
    }

    private void erase(boolean held) {
        if (typed.length() == 0) return;
        typed.setLength(held ? 0 : typed.length() - 1);
        refresh();
    }

    private void refresh() {
        String shown = spaced(typed.toString());
        number.setText(shown);
        // Cabe siempre: se encoge según crece.
        number.setTextSize(shown.length() <= 12 ? 40 : shown.length() <= 17 ? 30 : shown.length() <= 26 ? 20 : 13);
        erase.setVisibility(typed.length() == 0 ? View.INVISIBLE : View.VISIBLE);
        message.setText("");
    }

    /** Un número español, de tres en tres; los demás, como están. */
    static String spaced(String n) {
        String prefix = n.startsWith("+34") ? "+34 " : "", rest = prefix.isEmpty() ? n : n.substring(3);
        if (rest.length() < 4 || rest.length() > 9 || "6789".indexOf(rest.charAt(0)) < 0 || !TextUtils.isDigitsOnly(rest)) {
            return prefix + rest;
        }
        StringBuilder out = new StringBuilder(prefix);
        for (int i = 0; i < rest.length(); i++) {
            if (i > 0 && i % 3 == 0) out.append(' ');
            out.append(rest.charAt(i));
        }
        return out.toString();
    }

    // ---- Llamar ----

    private void call(String to) {
        if (to.isEmpty()) {
            // Como en Android: con el teclado vacío, pone la última llamada hecha.
            String last = lastDialled();
            if (last != null) typed.append(last);
            refresh();
            return;
        }
        if (to.indexOf('*') >= 0 || to.indexOf('#') >= 0) {
            say(R.string.codes, true);
            return;
        }
        // Sin cobertura se intenta igual: una emergencia puede entrar por otra red.
        TelephonyManager phone = getSystemService(TelephonyManager.class);
        boolean sim = phone.getSimState() == TelephonyManager.SIM_STATE_READY;
        say(!sim ? R.string.no_sim : phone.getDataNetworkType() == 0 ? R.string.no_service : R.string.calling, false);
        getSystemService(TelecomManager.class).placeCall(Uri.fromParts("tel", to, null), null);
        message.removeCallbacks(check);
        message.postDelayed(check, 5000);
    }

    /** Si a estas alturas no ha salido la pantalla de llamada, es que no se pudo. */
    private void check() {
        if (!getSystemService(TelecomManager.class).isInCall()) say(R.string.failed, true);
    }

    private void say(int what, boolean bad) {
        show(false);
        message.setText(what);
        message.setTextColor(getColor(bad ? R.color.bad : R.color.faint));
    }

    // ---- Recientes ----

    private View recent() {
        LinearLayout page = column();
        TextView title = text(getString(R.string.recent), 28, R.color.text);
        title.setPadding(px(24), px(28), px(24), px(16));
        page.addView(title);
        list = column();
        list.setPadding(px(12), 0, px(12), px(16));
        ScrollView scroll = new ScrollView(this);
        scroll.addView(list);
        page.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1));
        return page;
    }

    private Cursor calls() {
        return getContentResolver().query(CallLog.Calls.CONTENT_URI, new String[] { CallLog.Calls.NUMBER,
                CallLog.Calls.TYPE, CallLog.Calls.DATE, CallLog.Calls.DURATION }, null, null, null);
    }

    private String lastDialled() {
        try (Cursor c = calls()) {
            while (c != null && c.moveToNext()) if (c.getInt(1) == CallLog.Calls.OUTGOING_TYPE) return c.getString(0);
        }
        return null;
    }

    private void fill() {
        list.removeAllViews();
        names.clear();
        try (Cursor c = calls()) {
            for (int i = 0; c != null && i < SHOWN && c.moveToNext(); i++) {
                list.addView(row(c.getString(0), c.getInt(1), c.getLong(2), c.getLong(3)));
            }
        }
        if (list.getChildCount() == 0) {
            TextView none = text(getString(R.string.empty), 16, R.color.faint);
            none.setPadding(px(12), px(8), px(12), 0);
            list.addView(none);
        }
    }

    private View row(String to, int type, long when, long seconds) {
        boolean missed = type == CallLog.Calls.MISSED_TYPE, out = type == CallLog.Calls.OUTGOING_TYPE;
        LinearLayout row = new LinearLayout(this);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(px(16), 0, px(4), 0);
        GradientDrawable card = new GradientDrawable();
        card.setColor(getColor(R.color.card));
        card.setCornerRadius(20 * dp);
        row.setBackground(card);
        ImageView arrow = new ImageView(this);
        arrow.setImageResource(missed ? R.drawable.ic_missed : out ? R.drawable.ic_out : R.drawable.ic_in);
        row.addView(arrow, new LinearLayout.LayoutParams(px(22), px(22)));

        LinearLayout lines = column();
        lines.setPadding(px(16), 0, px(8), 0);
        TextView who = text(TextUtils.isEmpty(to) ? getString(R.string.hidden) : name(to), 18, missed ? R.color.bad : R.color.text);
        who.setSingleLine(true);
        lines.addView(who);
        String how = missed ? getString(R.string.missed)
                : type == CallLog.Calls.REJECTED_TYPE ? getString(R.string.refused)
                : seconds == 0 ? getString(R.string.unanswered) : seconds / 60 + ":" + (seconds % 60 < 10 ? "0" : "") + seconds % 60;
        lines.addView(text(how + " · " + day(when), 14, R.color.faint));
        row.addView(lines, new LinearLayout.LayoutParams(0, -2, 1));
        if (!TextUtils.isEmpty(to)) {
            row.addView(new Pill(this, 0, getColor(R.color.accent), 0, held -> { if (!held) call(to); })
                    .icon(R.drawable.ic_call_row, R.string.call), new LinearLayout.LayoutParams(px(56), px(56)));
            row.setOnClickListener(v -> {
                typed.setLength(0);
                typed.append(to);
                refresh();
                show(false);
            });
        }
        LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(-1, px(72));
        at.setMargins(0, px(2), 0, px(2));
        row.setLayoutParams(at);
        return row;
    }

    /** El contacto con ese número o, si no hay, el número. */
    private String name(String to) {
        String known = names.get(to);
        if (known != null) return known;
        String found = spaced(to);
        Uri uri = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(to));
        try (Cursor c = getContentResolver().query(uri, new String[] { ContactsContract.PhoneLookup.DISPLAY_NAME }, null, null, null)) {
            if (c != null && c.moveToFirst() && !TextUtils.isEmpty(c.getString(0))) found = c.getString(0);
        } catch (RuntimeException e) {
            // Sin contactos: el número basta.
        }
        names.put(to, found);
        return found;
    }

    private String day(long when) {
        Calendar now = Calendar.getInstance(), then = Calendar.getInstance();
        then.setTimeInMillis(when);
        int minute = then.get(Calendar.MINUTE);
        String hour = then.get(Calendar.HOUR_OF_DAY) + (minute < 10 ? ":0" : ":") + minute;
        if (same(now, then)) return hour;
        now.add(Calendar.DAY_OF_YEAR, -1);
        if (same(now, then)) return getString(R.string.yesterday) + ", " + hour;
        return DateFormat.getDateInstance(DateFormat.MEDIUM).format(new Date(when));
    }

    private static boolean same(Calendar a, Calendar b) {
        return a.get(Calendar.YEAR) == b.get(Calendar.YEAR) && a.get(Calendar.DAY_OF_YEAR) == b.get(Calendar.DAY_OF_YEAR);
    }

    // ---- Pestañas de abajo ----

    private final class Tab {
        final ImageView image = new ImageView(PhoneActivity.this);
        final TextView label;

        Tab(LinearLayout nav, int icon, int name, boolean recents) {
            LinearLayout tab = column();
            tab.setGravity(Gravity.CENTER);
            image.setImageResource(icon);
            image.setPadding(px(20), px(4), px(20), px(4));
            tab.addView(image, new LinearLayout.LayoutParams(px(64), px(32)));
            label = text(getString(name), 13, R.color.text);
            label.setPadding(0, px(4), 0, 0);
            label.setGravity(Gravity.CENTER);
            tab.addView(label);
            tab.setOnClickListener(v -> show(recents));
            nav.addView(tab, new LinearLayout.LayoutParams(0, -1, 1));
        }

        void set(boolean on) {
            GradientDrawable pill = new GradientDrawable();
            pill.setCornerRadius(16 * dp);
            pill.setColor(on ? getColor(R.color.pill) : 0);
            image.setBackground(pill);
            label.setTextColor(getColor(on ? R.color.text : R.color.faint));
        }
    }

    private void show(boolean recents) {
        keypad.setVisibility(recents ? View.GONE : View.VISIBLE);
        recent.setVisibility(recents ? View.VISIBLE : View.GONE);
        keypadTab.set(!recents);
        recentTab.set(recents);
    }

    // ---- Piezas ----

    private int px(int v) { return Math.round(v * dp); }

    private LinearLayout column() {
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.VERTICAL);
        return l;
    }

    private TextView text(String s, int size, int color) {
        TextView t = new TextView(this);
        t.setText(s);
        t.setTextSize(size);
        t.setTextColor(getColor(color));
        return t;
    }
}
