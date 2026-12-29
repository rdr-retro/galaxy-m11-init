package es.raul.asteroid.navegador;

import android.app.Activity;
import android.content.res.Configuration;
import android.graphics.drawable.GradientDrawable;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.Typeface;
import android.os.Bundle;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.text.Spanned;
import android.text.method.LinkMovementMethod;
import android.text.style.*;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.widget.*;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.concurrent.*;

public final class WebActivity extends Activity {
    private static final String HOME = "about:inicio";
    private final ArrayList<String> history = new ArrayList<>();
    private final ExecutorService worker = Executors.newSingleThreadExecutor(
        job -> new Thread(null, job, "Toby-Rust", 32L * 1024 * 1024));
    private Future<?> pending;
    private int generation;
    private int position = -1;
    private ImageButton control, back, forward, star, tabButton;
    private FrameLayout root;
    private final ArrayList<Bundle> tabs = new ArrayList<>();
    private int activeTab, restoreY;
    private FrameLayout bottom;
    private String currentTitle;
    private android.content.SharedPreferences bookmarks;
    private View dismiss;
    private EditText address;
    private LinearLayout menu, savedPages;
    private ScrollView savedScroll;
    private FrameLayout content;
    private boolean menuOpen;
    private int pageColor = Color.WHITE;
    private int menuColor = Color.WHITE;
    private ScrollView scroll;
    private PageView page;
    private final java.util.Map<String, Bitmap> images = new java.util.HashMap<>();
    private final java.util.Set<String> loading = new java.util.HashSet<>();
    private float density;

    private int dp(int value) { return Math.round(density * value); }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        bookmarks = getSharedPreferences("bookmarks", MODE_PRIVATE);
        density = getResources().getDisplayMetrics().density;
        getWindow().setDecorFitsSystemWindows(false);
        getWindow().setNavigationBarContrastEnforced(false);
        getWindow().setStatusBarContrastEnforced(false);
        getWindow().setNavigationBarColor(Color.TRANSPARENT);
        getWindow().setStatusBarColor(Color.TRANSPARENT);
        getWindow().setNavigationBarDividerColor(Color.TRANSPARENT);
        root = new FrameLayout(this);
        root.setBackgroundColor(Color.WHITE);
        root.setOnApplyWindowInsetsListener((view, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            menu.setPadding(bars.left + dp(12), bars.top + dp(22), bars.right + dp(12), bars.bottom);
            bottom.setPadding(bars.left + dp(18), 0, bars.right + dp(18), bars.bottom + dp(12));
            scroll.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            FrameLayout.LayoutParams params = (FrameLayout.LayoutParams) control.getLayoutParams();
            params.setMargins(bars.left + dp(18), bars.top + dp(12), 0, 0);
            control.setLayoutParams(params);
            FrameLayout.LayoutParams field = (FrameLayout.LayoutParams) address.getLayoutParams();
            field.setMargins(bars.left + dp(82), bars.top + dp(12), bars.right + dp(18), 0);
            address.setLayoutParams(field);
            updateSystemBars();
            return WindowInsets.CONSUMED;
        });
        menu = new LinearLayout(this);
        menu.setPadding(dp(12), dp(22), dp(12), 0);
        menu.setOrientation(LinearLayout.VERTICAL);
        menu.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        menu.addView(menuRow(R.string.home, R.drawable.ic_home, v -> {
            setMenu(false);
            visit(HOME);
        }));
        menu.addView(menuRow(R.string.settings, R.drawable.ic_settings, v -> {
            Intent settings = new Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    android.net.Uri.fromParts("package", getPackageName(), null));
            startActivity(settings);
        }));
        savedScroll = new ScrollView(this);
        savedScroll.setVerticalScrollBarEnabled(false);
        savedScroll.setVerticalFadingEdgeEnabled(true);
        savedScroll.setFadingEdgeLength(dp(42));
        savedScroll.setOverScrollMode(View.OVER_SCROLL_NEVER);
        savedPages = new LinearLayout(this);
        savedPages.setOrientation(LinearLayout.VERTICAL);
        savedScroll.addView(savedPages, new ScrollView.LayoutParams(-1, -2));
        LinearLayout.LayoutParams listParams = new LinearLayout.LayoutParams(-1, 0, 1);
        listParams.topMargin = dp(26);
        menu.addView(savedScroll, listParams);
        savedScroll.setOnScrollChangeListener((v,x,y,oldX,oldY) -> updateEdges());
        savedScroll.addOnLayoutChangeListener((v,l,t,r,b,ol,ot,or,ob) -> updateEdges());
        savedPages.addOnLayoutChangeListener((v,l,t,r,b,ol,ot,or,ob) -> updateEdges());
        LinearLayout footer = new LinearLayout(this);
        footer.setPadding(dp(4), dp(12), dp(4), dp(12));
        TextView create = new TextView(this);
        create.setText("Nueva pestaña");
        create.setGravity(Gravity.CENTER);
        create.setTextSize(15);
        create.setTypeface(Typeface.DEFAULT_BOLD);
        create.setTextColor(Color.WHITE);
        GradientDrawable blue = new GradientDrawable();
        blue.setCornerRadius(dp(26));
        blue.setColor(0xff1762df);
        create.setBackground(blue);
        create.setOnClickListener(v -> {
            rememberTab();
            tabs.add(new Bundle());
            switchTab(tabs.size() - 1);
        });
        create.setFocusable(true);
        footer.addView(create, new LinearLayout.LayoutParams(0, dp(52), 1));
        tabButton = circleButton(R.drawable.ic_tabs, R.string.tabs, v -> showTabs());
        LinearLayout.LayoutParams grid = new LinearLayout.LayoutParams(dp(52), dp(52));
        grid.leftMargin = dp(10);
        footer.addView(tabButton, grid);
        menu.addView(footer, new LinearLayout.LayoutParams(-1, -2));
        root.addView(menu, new FrameLayout.LayoutParams(-1, -1));
        content = new FrameLayout(this);
        content.setBackgroundColor(Color.WHITE);
        content.setOutlineProvider(new android.view.ViewOutlineProvider() {
            @Override public void getOutline(View view, android.graphics.Outline outline) {
                float fraction = Math.min(1f, view.getTranslationX() / Math.max(1f, menuOffset()));
                outline.setRoundRect(0, 0, view.getWidth(), view.getHeight(), dp(48) * fraction);
            }
        });
        content.setClipToOutline(true);
        root.addView(content, new FrameLayout.LayoutParams(-1, -1));
        content.addOnLayoutChangeListener((v, l, t, r, b, oldL, oldT, oldR, oldB) -> {
            if (r - l != oldR - oldL) {
                v.animate().cancel();
                menu.getLayoutParams().width = (int) menuOffset();
                menu.requestLayout();
                v.setTranslationX(menuOpen ? menuOffset() : 0);
                v.invalidateOutline();
            }
        });
        scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        page = new PageView(this);
        page.setListener(new PageView.Listener() {
            @Override public void onNavigate(String url) { visit(url); }
            @Override public void onSubmit(String url) { visit(url); }
            @Override public Bitmap loadImage(String url) {
                synchronized (images) {
                    Bitmap cached = images.get(url);
                    if (cached != null || loading.contains(url)) return cached;
                    loading.add(url);
                }
                new Thread(() -> {
                    byte[] bytes = Engine.fetchImage(url);
                    Bitmap bitmap = bytes == null ? null
                        : BitmapFactory.decodeByteArray(bytes, 0, bytes.length);
                    synchronized (images) {
                        loading.remove(url);
                        if (bitmap != null) images.put(url, bitmap);
                    }
                    if (bitmap != null) runOnUiThread(() -> page.imageReady(url, bitmap));
                }, "Toby-Img").start();
                return null;
            }
        });
        FrameLayout document = new FrameLayout(this);
        document.setPadding(0, dp(80), 0, dp(86));
        document.addView(page, new FrameLayout.LayoutParams(-1, -2));
        scroll.addView(document, new ScrollView.LayoutParams(-1, -2));
        content.addView(scroll, new FrameLayout.LayoutParams(-1, -1));
        control = new ImageButton(this);
        control.setImageResource(R.drawable.ic_menu);
        control.setScaleType(ImageView.ScaleType.CENTER);
        control.setPadding(0, 0, 0, 0);
        control.setContentDescription(getString(R.string.menu_open));
        control.setElevation(dp(6));
        control.setOnClickListener(v -> setMenu(!menuOpen));
        control.setFocusable(true);
        FrameLayout.LayoutParams placement = new FrameLayout.LayoutParams(dp(54), dp(54),
                Gravity.LEFT | Gravity.TOP);
        placement.setMargins(dp(18), dp(12), 0, 0);
        content.addView(control, placement);
        content.setFocusableInTouchMode(true);
        address = new EditText(this);
        address.setHint(R.string.address);
        address.setTextSize(15);
        address.setSingleLine(true);
        address.setSelectAllOnFocus(true);
        address.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
        address.setInputType(android.text.InputType.TYPE_CLASS_TEXT |
                android.text.InputType.TYPE_TEXT_VARIATION_URI);
        address.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_GO);
        address.setElevation(dp(6));
        address.setOnEditorActionListener((v, action, event) -> {
            String text = v.getText().toString().trim();
            if (text.isEmpty()) return true;
            if (!isPage(text) && !HOME.equals(text)) {
                text = text.contains(".") && !text.contains(" ") && !text.contains("://")
                    ? "https://" + text : "https://html.duckduckgo.com/html/?q=" + android.net.Uri.encode(text);
            }
            if (menuOpen) setMenu(false);
            visit(text);
            return true;
        });
        // Márgenes iniciales sin esperar a los insets: en Asteroid la VM
        // no dispara OnApplyWindowInsetsListener, y sin esto la píldora
        // nace a todo el ancho tapando el botón de menú.
        FrameLayout.LayoutParams field = new FrameLayout.LayoutParams(
                -1, dp(54), Gravity.TOP | Gravity.LEFT);
        field.setMargins(dp(82), dp(12), dp(18), 0);
        content.addView(address, field);
        bottom = new FrameLayout(this);
        LinearLayout arrows = new LinearLayout(this);
        back = circleButton(R.drawable.ic_back, R.string.back, v -> move(-1));
        forward = circleButton(R.drawable.ic_forward, R.string.forward, v -> move(1));
        arrows.addView(back, dp(52), dp(52));
        LinearLayout.LayoutParams next = new LinearLayout.LayoutParams(dp(52), dp(52));
        next.leftMargin = dp(12);
        arrows.addView(forward, next);
        arrows.setClipChildren(false);
        bottom.setClipToPadding(false);
        bottom.setClipChildren(false);
        bottom.addView(arrows, new FrameLayout.LayoutParams(-2, -2, Gravity.CENTER_HORIZONTAL));
        star = circleButton(R.drawable.ic_star, R.string.bookmarks, v -> editBookmark(history.get(position)));
        bottom.addView(star, new FrameLayout.LayoutParams(dp(52), dp(52), Gravity.RIGHT));
        content.addView(bottom, new FrameLayout.LayoutParams(-1, -2, Gravity.BOTTOM));
        dismiss = new View(this);
        dismiss.setBackgroundColor(0x16000000);
        dismiss.setContentDescription(getString(R.string.menu_close));
        dismiss.setOnClickListener(v -> setMenu(false));
        dismiss.setVisibility(View.GONE);
        dismiss.setElevation(dp(8));
        content.addView(dismiss, new FrameLayout.LayoutParams(-1, -1));
        setContentView(root);
        if (state == null) showLaunchIcon(root);
        refreshBookmarks();
        updateControl(getResources().getConfiguration());
        if (state != null && state.containsKey("tabCount")) {
            for (int i = 0; i < state.getInt("tabCount"); i++) tabs.add(state.getBundle("tab" + i));
            switchTab(state.getInt("activeTab"));
        } else {
            tabs.add(new Bundle());
            open(getIntent());
        }
    }

    private void rememberTab() {
        Bundle tab = tabs.get(activeTab);
        tab.putStringArrayList("history", new ArrayList<>(history));
        tab.putInt("position", position);
        tab.putInt("y", scroll.getScrollY());
        tab.putString("title", currentTitle);
    }

    private void switchTab(int index) {
        if (menuOpen) setMenu(false);
        activeTab = index;
        Bundle tab = tabs.get(index);
        history.clear();
        position = -1;
        if (!tab.containsKey("history")) visit(HOME);
        else {
            history.addAll(tab.getStringArrayList("history"));
            position = tab.getInt("position");
            restoreY = tab.getInt("y");
            load();
        }
    }

    private void showTabs() {
        rememberTab();
        android.app.AlertDialog dialog = new android.app.AlertDialog.Builder(this)
            .setTitle("Pestañas (" + tabs.size() + ")").setNegativeButton("Cerrar", null).create();
        ScrollView list = new ScrollView(this);
        LinearLayout rows = new LinearLayout(this);
        rows.setOrientation(LinearLayout.VERTICAL);
        list.addView(rows);
        for (int i = 0; i < tabs.size(); i++) {
            final int index = i;
            Bundle tab = tabs.get(i);
            String url = tab.getStringArrayList("history").get(tab.getInt("position"));
            String title = tab.getString("title");
            if (title == null || title.isEmpty()) title = url;
            LinearLayout row = new LinearLayout(this);
            TextView label = menuRow(title, 0, v -> {
                dialog.dismiss();
                if (activeTab == index) setMenu(false); else switchTab(index);
            });
            if (activeTab == i) {
                label.setTextColor(0xff1762df);
                label.setTypeface(Typeface.DEFAULT_BOLD);
            }
            row.addView(label, new LinearLayout.LayoutParams(0, dp(56), 1));
            TextView close = new TextView(this);
            close.setText("×");
            close.setTextSize(24);
            close.setGravity(Gravity.CENTER);
            close.setContentDescription("Cerrar pestaña " + title);
            close.setOnClickListener(v -> {
                dialog.dismiss();
                tabs.remove(index);
                if (tabs.isEmpty()) tabs.add(new Bundle());
                if (index == activeTab) switchTab(Math.min(index, tabs.size() - 1));
                else {
                    if (index < activeTab) activeTab--;
                    showTabs();
                }
            });
            row.addView(close, dp(52), dp(56));
            rows.addView(row);
        }
        dialog.setView(list);
        dialog.show();
    }

    private void showLaunchIcon(FrameLayout root) {
        FrameLayout cover = new FrameLayout(this);
        boolean night = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        cover.setBackgroundColor(night ? 0xff121212 : Color.WHITE);
        cover.setClickable(true);
        cover.setElevation(dp(12));
        ImageView logo = new ImageView(this);
        logo.setImageResource(R.drawable.toby);
        logo.setContentDescription(getString(R.string.app_name));
        cover.addView(logo, new FrameLayout.LayoutParams(dp(216), dp(216), Gravity.CENTER));
        root.addView(cover, new FrameLayout.LayoutParams(-1, -1));
        cover.postDelayed(() -> {
            if (!isDestroyed()) cover.animate().alpha(0f).setDuration(220)
                    .withEndAction(() -> root.removeView(cover)).start();
        }, 2000);
    }

    @Override public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        updateControl(config);
    }

    private TextView menuRow(int label, int icon, View.OnClickListener action) {
        return menuRow(getString(label), icon, action);
    }

    private TextView menuRow(String label, int icon, View.OnClickListener action) {
        TextView row = new TextView(this);
        row.setSingleLine(true);
        row.setEllipsize(android.text.TextUtils.TruncateAt.END);
        row.setText(label);
        row.setTextSize(17);
        row.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
        row.setPadding(dp(16), 0, dp(16), 0);
        row.setCompoundDrawablesRelativeWithIntrinsicBounds(icon, 0, 0, 0);
        row.setCompoundDrawablePadding(dp(18));
        row.setLayoutParams(new LinearLayout.LayoutParams(-1, dp(58)));
        row.setOnClickListener(action);
        row.setFocusable(true);
        return row;
    }

    private ImageButton circleButton(int icon, int label, View.OnClickListener action) {
        ImageButton button = new ImageButton(this);
        button.setPadding(0, 0, 0, 0);
        button.setImageResource(icon);
        button.setContentDescription(getString(label));
        button.setElevation(dp(5));
        button.setOnClickListener(action);
        return button;
    }

    private void move(int delta) {
        int target = position + delta;
        if (target < 0 || target >= history.size()) return;
        position = target;
        load();
    }

    private void updateNavigation() {
        back.setEnabled(position > 0);
        forward.setEnabled(position + 1 < history.size());
        star.setEnabled(currentTitle != null && isPage(history.get(position)));
        boolean saved = star.isEnabled() && bookmarks.contains(history.get(position));
        star.setImageResource(saved ? R.drawable.ic_saved : R.drawable.ic_star);
        star.setContentDescription(saved ? "Editar marcador" : "Añadir marcador");
        for (ImageButton b : new ImageButton[]{back, forward, star})
            b.setImageAlpha(b.isEnabled() ? 255 : 90);
    }

    private void editBookmark(String url) {
        String original = bookmarks.getString(url, currentTitle);
        EditText name = new EditText(this);
        name.setSingleLine(true);
        name.setText(original);
        name.setSelectAllOnFocus(true);
        FrameLayout box = new FrameLayout(this);
        box.setPadding(dp(22), dp(8), dp(22), 0);
        box.addView(name);
        boolean saved = bookmarks.contains(url);
        android.app.AlertDialog.Builder dialog = new android.app.AlertDialog.Builder(this)
            .setTitle(saved ? "Renombrar" : "Añadir marcador")
            .setView(box)
            .setNegativeButton("Cancelar", null)
            .setPositiveButton("Aceptar", (d, which) -> {
                String value = name.getText().toString().trim();
                bookmarks.edit().putString(url, value.isEmpty() ? original : value).apply();
                refreshBookmarks();
                updateNavigation();
                Toast.makeText(this, "Marcador guardado", Toast.LENGTH_SHORT).show();
            });
        dialog.show();
    }

    private void bookmarkActions(String url) {
        android.app.AlertDialog dialog = new android.app.AlertDialog.Builder(this)
            .setTitle(bookmarks.getString(url, url))
            .setItems(new String[]{"Renombrar", "Eliminar"}, (d, which) -> {
                if (which == 0) editBookmark(url);
                else {
                    bookmarks.edit().remove(url).apply();
                    refreshBookmarks();
                    updateNavigation();
                }
            }).create();
        dialog.show();
        ListView list = dialog.getListView();
        list.post(() -> {
            View remove = list.getChildAt(1);
            if (remove instanceof TextView) ((TextView) remove).setTextColor(0xffd21f32);
        });
    }

    private void refreshBookmarks() {
        savedPages.removeAllViews();
        ArrayList<String> urls = new ArrayList<>(bookmarks.getAll().keySet());
        urls.sort((a,b) -> bookmarks.getString(a,a).compareToIgnoreCase(bookmarks.getString(b,b)));
        for (String url : urls) {
            TextView row = menuRow(bookmarks.getString(url, url), 0, v -> {
                setMenu(false);
                visit(url);
            });
            row.setOnLongClickListener(v -> { bookmarkActions(url); return true; });
            row.setTextSize(16);
            savedPages.addView(row);
        }
        styleRows();
        savedScroll.post(this::updateEdges);
    }

    private void updateEdges() {
        if (android.os.Build.VERSION.SDK_INT < 31) return;
        int top = savedScroll.getScrollY();
        int bottom = top + savedScroll.getHeight();
        for (int i = 0; i < savedPages.getChildCount(); i++) {
            View row = savedPages.getChildAt(i);
            if (row.getBottom() <= top || row.getTop() >= bottom) continue;
            int distance = Integer.MAX_VALUE;
            if (savedScroll.canScrollVertically(-1)) distance = row.getBottom() - top;
            if (savedScroll.canScrollVertically(1)) distance = Math.min(distance, bottom - row.getTop());
            int strength = Math.max(0, Math.round(8f * (1f - distance / (float) dp(92))));
            if (Integer.valueOf(strength).equals(row.getTag())) continue;
            row.setTag(strength);
            float radius = strength * density * 0.55f;
            row.setRenderEffect(strength == 0 ? null : android.graphics.RenderEffect.createBlurEffect(
                    radius, radius, android.graphics.Shader.TileMode.CLAMP));
        }
    }

    private void styleRows() {
        boolean night = menuColor != Color.WHITE;
        int ink = night ? 0xfff1f3f5 : 0xff202833;
        for (int i = 0; i < 2 + savedPages.getChildCount(); i++) {
            TextView row = (TextView) (i < 2 ? menu.getChildAt(i) : savedPages.getChildAt(i - 2));
            row.setTextColor(ink);
            row.setCompoundDrawableTintList(android.content.res.ColorStateList.valueOf(ink));
            row.setBackground(new android.graphics.drawable.RippleDrawable(
                android.content.res.ColorStateList.valueOf(night ? 0x30ffffff : 0x18000000),
                null, new android.graphics.drawable.ColorDrawable(Color.WHITE)));
        }
    }

    private void updateControl(Configuration config) {
        boolean night = (config.uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        menuColor = night ? 0xff121212 : Color.WHITE;
        menu.setBackgroundColor(menuColor);
        root.setBackgroundColor(menuColor);
        int ink = night ? 0xfff1f3f5 : 0xff202833;
        styleRows();
        updateSystemBars();
        GradientDrawable circle = new GradientDrawable();
        circle.setShape(GradientDrawable.OVAL);
        circle.setColor(night ? Color.BLACK : Color.WHITE);
        circle.setStroke(dp(1), night ? 0x40ffffff : 0x18000000);
        for (ImageButton b : new ImageButton[]{back, forward, star, tabButton}) {
            b.setBackground(circle.getConstantState().newDrawable().mutate());
            b.setImageTintList(android.content.res.ColorStateList.valueOf(ink));
        }
        control.setBackground(circle);
        control.setImageTintList(android.content.res.ColorStateList.valueOf(ink));
        GradientDrawable pill = new GradientDrawable();
        pill.setCornerRadius(dp(27));
        pill.setColor(night ? Color.BLACK : Color.WHITE);
        pill.setStroke(dp(1), night ? 0x40ffffff : 0x18000000);
        address.setBackground(pill);
        address.setPadding(dp(18), 0, dp(18), 0);
        address.setTextColor(ink);
        address.setHintTextColor(night ? 0xffb5bbc4 : 0xff616975);
    }

    private void updateSystemBars() {
        WindowInsetsController controller = getWindow().getDecorView().getWindowInsetsController();
        if (controller == null) return;
        int flags = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                | WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS;
        int color = menuOpen ? menuColor : pageColor;
        boolean light = Color.alpha(color) < 128 || Color.luminance(color) > 0.4f;
        controller.setSystemBarsAppearance(light ? flags : 0, flags);
    }

    private float menuOffset() {
        int width = content.getWidth();
        return Math.max(0, width - Math.max(dp(106), width * 0.16f));
    }

    private void setMenu(boolean open) {
        if (open) stopEditing();
        control.setContentDescription(getString(open ? R.string.menu_close : R.string.menu_open));
        menuOpen = open;
        menu.setImportantForAccessibility(open ? View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
                : View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        updateSystemBars();
        dismiss.setVisibility(open ? View.VISIBLE : View.GONE);
        scroll.setImportantForAccessibility(open ? View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                : View.IMPORTANT_FOR_ACCESSIBILITY_AUTO);
        content.animate().cancel();
        content.animate().translationX(open ? menuOffset() : 0)
                .setUpdateListener(animation -> content.invalidateOutline())
                .setDuration(260).setInterpolator(new android.view.animation.DecelerateInterpolator())
                .start();
    }

    private static boolean isPage(String url) {
        return url != null && (url.startsWith("https://") || url.startsWith("http://"));
    }

    private void open(Intent intent) {
        String url = intent == null ? null : intent.getDataString();
        visit(isPage(url) ? url : HOME);
    }

    private void visit(String url) {
        if (!HOME.equals(url) && !isPage(url)) return;
        if (url.length() > 8192) {
            Toast.makeText(this, "Dirección demasiado larga", Toast.LENGTH_SHORT).show();
            return;
        }
        while (history.size() > position + 1) history.remove(history.size() - 1);
        if (position < 0 || !history.get(position).equals(url)) history.add(url);
        if (history.size() > 20) history.remove(0);
        position = history.size() - 1;
        load();
    }

    private void stopEditing() {
        content.requestFocus();
        getSystemService(android.view.inputmethod.InputMethodManager.class)
                .hideSoftInputFromWindow(content.getWindowToken(), 0);
    }

    private void load() {
        stopEditing();
        address.setText(HOME.equals(history.get(position)) ? "" : history.get(position));
        final String url = history.get(position);
        currentTitle = null;
        updateNavigation();
        final int request = ++generation;
        int targetY = restoreY;
        restoreY = 0;
        if (pending != null) pending.cancel(true);
        pageColor = Color.WHITE;
        scroll.setBackgroundColor(pageColor);
        updateSystemBars();
        page.setVisibility(View.INVISIBLE);
        int width = (int) (getResources().getDisplayMetrics().widthPixels / density);
        int height = (int) (getResources().getDisplayMetrics().heightPixels / density);
        pending = worker.submit(() -> {
            try {
                JSONObject result = new JSONObject(Engine.load(url, width, height));
                if (result.has("error")) throw new JSONException(result.getString("error"));
                String actual = result.getString("url");
                if (actual.length() > 8192) throw new JSONException("Dirección demasiado larga");
                int bg = result.getInt("background");
                runOnUiThread(() -> {
                    if (generation != request) return;
                    history.set(position, actual);
                    currentTitle = result.optString("title", "").trim();
                    if (currentTitle.isEmpty()) currentTitle = actual;
                    updateNavigation();
                    if (!address.hasFocus()) address.setText(HOME.equals(actual) ? "" : actual);
                    pageColor = bg;
                    scroll.setBackgroundColor(bg);
                    updateSystemBars();
                    page.setBackgroundColor(bg);
                    page.setVisibility(View.VISIBLE);
                    page.setPage(result, width, height);
                    scroll.post(() -> { if (request == generation) scroll.scrollTo(0, targetY); });
                });
            } catch (Exception | LinkageError e) {
                runOnUiThread(() -> {
                    if (generation != request) return;
                    Toast.makeText(WebActivity.this,
                        "No se pudo abrir la página: " + e.getMessage(),
                        Toast.LENGTH_LONG).show();
                });
            }
        });
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (menuOpen) setMenu(false);
        setIntent(intent);
        open(intent);
    }
    @Override protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        rememberTab();
        state.putInt("tabCount", tabs.size());
        state.putInt("activeTab", activeTab);
        for (int i = 0; i < tabs.size(); i++) state.putBundle("tab" + i, tabs.get(i));
    }
    @Override protected void onDestroy() {
        generation++;
        worker.shutdownNow();
        super.onDestroy();
    }
    @Override public void onBackPressed() {
        if (menuOpen) { setMenu(false); return; }
        if (position > 0) { position--; load(); } else super.onBackPressed();
    }
}
