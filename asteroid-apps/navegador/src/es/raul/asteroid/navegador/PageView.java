package es.raul.asteroid.navegador;

import android.app.AlertDialog;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.os.Looper;
import android.text.InputType;
import android.util.AttributeSet;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.widget.EditText;
import org.json.JSONArray;
import org.json.JSONObject;
import java.io.UnsupportedEncodingException;
import java.net.URLEncoder;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Renderizador Android del motor Toby: recibe el JSON con "visuals" que
 * produce el motor Rust y lo maqueta/pinta con Canvas, portando la lógica
 * de desktop_layout.py (Node, Layout.layout/flow/flex/place_absolutes,
 * Painter.paint).
 *
 * El layout se hace en píxeles CSS y al pintar se escala por la densidad
 * del dispositivo. El scroll lo hace el ScrollView padre: esta vista mide
 * el ancho dado y el alto del contenido.
 */
public class PageView extends View {

    public interface Listener {
        void onNavigate(String url);
        void onSubmit(String url);
        /** Puede devolver null: la imagen llegará luego vía imageReady(). */
        Bitmap loadImage(String url);
    }

    // ------------------------------------------------------------------
    // Modelo
    // ------------------------------------------------------------------

    static final class Choice {
        final String label, value;
        final boolean selected;
        Choice(String label, String value, boolean selected) {
            this.label = label; this.value = value; this.selected = selected;
        }
    }

    static final class Form {
        boolean post;
        String action = "";
        final List<String[]> fields = new ArrayList<>();
    }

    /** Un elemento. El espacio colapsable se queda en el árbol hasta partir líneas. */
    static final class Node {
        final List<Object> children = new ArrayList<>(); // Node o String
        final List<Choice> choices = new ArrayList<>();
        String tag = "#document", display = "Block", flt = "None", align = "Left";
        String url = "", label = "", kind = "", name = "", value = "", bgImage = "", media = "";
        float size = 16f, line = -1f, gap = 0f;
        boolean bold, under, strike, italic, pre, borderBox, column, autoL, autoR, nowrap;
        int fg = 0xff000000, bg = 0, border = 0, fill = 0, shadowColor = 0;
        final float[] margin = new float[4], padding = new float[4];
        float w = -1, h = -1, wp = -1, hp = -1, minw = 0, maxw = -1, maxp = -1;
        float radius = 0, bw = 0, minh = 0, maxh = -99999f, minPct = -99999f;
        final float[] bws = new float[4]; // borde por lado [t,r,b,l]
        int justify = 0, items = 0, valign = 0, form = -1;
        final float[] view = {0, 0, 24, 24};
        // paths: cada entrada [fillArgb, subpaths], subpath = [x,y,x,y...]
        final List<Object[]> paths = new ArrayList<>();
        int position = 0; // 0 static, 1 relative, 2 absolute, 3 fixed, 4 sticky
        final float[] inset = {-99999, -99999, -99999, -99999};
        final float[] insetPct = {-99999, -99999, -99999, -99999};
        float opacity = 1f, grow = 0f, shrink = 1f;
        boolean hidden, overflow, wrap;
        int alignSelf = 0, order = 0, z = 0;
        float shadowDx, shadowDy, shadowBlur;
        float translateX, translateY, translatePctX, translatePctY;

        Node() { }

        Node(JSONArray p) {
            tag = str(p, 2);
            display = nameOf(p, 3, DISPLAYS, "Block");
            flt = nameOf(p, 4, FLOATS, "None");
            align = nameOf(p, 5, ALIGNS, "Left");
            size = clamp((float) num(p, 6, 16), 0, 400);
            String f = str(p, 7);
            bold = flag(f, 0); under = flag(f, 1); strike = flag(f, 2); italic = flag(f, 3);
            pre = flag(f, 4); borderBox = flag(f, 5); column = flag(f, 6);
            autoL = flag(f, 7); autoR = flag(f, 8); nowrap = flag(f, 9);
            fg = color(p, 8); bg = color(p, 9); border = color(p, 10); fill = color(p, 11);
            quad(p.optJSONArray(12), margin);
            quad(p.optJSONArray(13), padding);
            JSONArray d = p.optJSONArray(14);
            if (d != null) {
                w = dim(d, 0); h = dim(d, 1); wp = dim(d, 2); hp = dim(d, 3);
                minw = Math.max(0, dim(d, 4)); maxw = dim(d, 5); maxp = dim(d, 6);
                radius = Math.max(0, dim(d, 7)); line = dim(d, 8);
                bw = Math.max(0, dim(d, 9)); gap = Math.max(0, dim(d, 10));
                for (int i = 0; i < 4; i++) bws[i] = bw;
                minh = Math.max(0, dim(d, 11));
            }
            justify = (int) num(p, 15, 0);
            items = (int) num(p, 16, 0);
            valign = (int) num(p, 17, 0);
            url = str(p, 18); label = str(p, 19); kind = str(p, 20);
            form = (int) num(p, 21, -1);
            name = str(p, 22); value = str(p, 23);
            JSONArray v = p.optJSONArray(24);
            if (v != null) for (int i = 0; i < 4 && i < v.length(); i++)
                view[i] = (float) v.optDouble(i, view[i]);
            JSONArray ps = p.optJSONArray(25);
            if (ps != null) for (int i = 0; i < ps.length(); i++) {
                JSONArray poly = ps.optJSONArray(i);
                if (poly == null) continue;
                int fillArgb = (int) poly.optLong(0, 0);
                List<float[]> subs = new ArrayList<>();
                JSONArray groups = poly.optJSONArray(1);
                if (groups != null) for (int j = 0; j < groups.length(); j++) {
                    JSONArray coords = groups.optJSONArray(j);
                    if (coords == null || coords.length() < 6) continue;
                    float[] flat = new float[coords.length()];
                    for (int k = 0; k < coords.length(); k++)
                        flat[k] = (float) coords.optDouble(k, 0);
                    subs.add(flat);
                }
                if (!subs.isEmpty()) paths.add(new Object[]{fillArgb, subs});
            }
            JSONArray e = p.optJSONArray(26);
            if (e != null) {
                position = (int) edim(e, 0, 0);
                for (int i = 0; i < 4; i++) {
                    inset[i] = edim(e, 1 + i, -99999);
                    insetPct[i] = edim(e, 5 + i, -99999);
                }
                opacity = clamp(edim(e, 9, 1), 0, 1);
                hidden = edim(e, 10, 0) == 1;
                overflow = edim(e, 11, 0) == 1;
                maxh = edim(e, 12, -99999);
                grow = Math.max(0, edim(e, 13, 0));
                shrink = Math.max(0, edim(e, 14, 1));
                alignSelf = (int) edim(e, 15, 0);
                order = (int) edim(e, 16, 0);
                z = (int) edim(e, 17, 0);
                shadowDx = edim(e, 18, 0); shadowDy = edim(e, 19, 0);
                shadowBlur = Math.max(0, edim(e, 20, 0));
                translateX = edim(e, 21, 0); translateY = edim(e, 22, 0);
                translatePctX = edim(e, 23, 0); translatePctY = edim(e, 24, 0);
                wrap = edim(e, 25, 0) == 1;
                minPct = edim(e, 26, -99999);
                // Borde por lado si el motor lo serializa (extra 27-30):
                // border-width:12px 0 no estrecha el contenido.
                if (e.length() > 30)
                    for (int i = 0; i < 4; i++)
                        bws[i] = Math.max(0, edim(e, 27 + i, bw));
            }
            shadowColor = color(p, 27);
            bgImage = str(p, 28);
            media = str(p, 29);
        }

        boolean block() {
            return "Block".equals(display) || "Flex".equals(display) || "Grid".equals(display)
                || "Row".equals(display) || "Table".equals(display) || "Cell".equals(display);
        }
        boolean gone() { return hidden || opacity == 0 || "None".equals(display); }
        boolean absolute() { return position == 2 || position == 3; }
        boolean isButton() {
            return "button".equals(tag) || "button".equals(kind)
                || "submit".equals(kind) || "reset".equals(kind);
        }
        boolean isControl() {
            return "input".equals(tag) || "textarea".equals(tag)
                || "button".equals(tag) || "select".equals(tag);
        }
        boolean isCheckable() { return "checkbox".equals(kind) || "radio".equals(kind); }
    }

    private static final String[] DISPLAYS = {"Block", "Inline", "InlineBlock", "Flex",
        "InlineFlex", "Grid", "Table", "Row", "Cell", "None"};
    private static final String[] FLOATS = {"None", "Left", "Right"};
    private static final String[] ALIGNS = {"Left", "Center", "Right", "Justify"};

    /** Caja medida, con hijos relativos al borde de contenido. */
    static final class Frag {
        final Node node;
        final String text;
        final List<Frag> children = new ArrayList<>();
        float x, y, left, top, w, h, cw, ch;
        // Espaciado efectivo del layout (puede venir comprimido en
        // filas flex estrechas); el pintado usa esto, no el CSS crudo.
        final float[] mar = new float[4], pad = new float[4], bws = new float[4];
        Frag(Node node) { this(node, null); }
        Frag(Node node, String text) { this.node = node; this.text = text; }
        Frag(Node node, float w, float h, String text) {
            this.node = node; this.text = text; this.w = this.cw = w; this.h = this.ch = h;
        }
        void place(Frag child, float x, float y) {
            child.x = x; child.y = y; children.add(child);
        }
    }

    static final class Hit {
        final RectF rect = new RectF();
        Node node;      // control o enlace
        String link;    // destino si es <a>
    }

    // ------------------------------------------------------------------
    // Estado
    // ------------------------------------------------------------------

    private Listener listener;
    private Node root = new Node();
    private final List<Form> forms = new ArrayList<>();
    private int pageBackground = Color.WHITE;
    private float cssWidth = 360, cssHeight = 640;
    private float jsonDensity = 1f;
    private Frag rootFrag;
    private float layoutWidth = -1, contentHeight = 0;
    private boolean dirty = true, layingOut = false;
    private String layoutError;
    private final List<Hit> hits = new ArrayList<>();
    private final Map<String, Bitmap> imageCache = new HashMap<>();
    private final Set<String> imageRequested = new HashSet<>();
    private final Map<String, String> edited = new HashMap<>(); // form\nname -> valor
    private final Set<String> checked = new HashSet<>();
    private final Map<String, Float> measureCache = new HashMap<>();
    private final Typeface[] typefaces = new Typeface[8];
    private final Paint fillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint strokePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint textPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint bitmapPaint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
    private int boxes, fragments;
    private float spacingScale = 1f;
    private float downX, downY;
    private long downTime;

    public PageView(Context context) { super(context); init(); }
    public PageView(Context context, AttributeSet attrs) { super(context, attrs); init(); }

    private void init() {
        setClickable(true);
        setFocusable(true);
    }

    public void setListener(Listener listener) { this.listener = listener; }

    private float density() {
        float d = getResources().getDisplayMetrics().density;
        return d > 0 ? d : 1f;
    }

    /**
     * Carga una página: JSON del motor con "visuals", "forms",
     * "background" y "density". cssWidth/cssHeight es el viewport en px CSS.
     */
    public void setPage(JSONObject page, float cssWidth, float cssHeight) {
        if (cssWidth > 0) this.cssWidth = cssWidth;
        if (cssHeight > 0) this.cssHeight = cssHeight;
        root = new Node();
        forms.clear();
        edited.clear();
        checked.clear();
        imageRequested.clear();
        pageBackground = page == null ? Color.WHITE
            : (int) page.optLong("background", 0xffffffffL);
        if ((pageBackground >>> 24) == 0) pageBackground = Color.WHITE;
        jsonDensity = page == null ? 1f : (float) page.optDouble("density", 1);
        if (page != null) {
            JSONArray visuals = page.optJSONArray("visuals");
            if (visuals != null) buildTree(visuals);
            JSONArray fs = page.optJSONArray("forms");
            if (fs != null) for (int i = 0; i < fs.length(); i++) {
                JSONArray item = fs.optJSONArray(i);
                Form form = new Form();
                if (item != null) {
                    Object post = item.opt(0);
                    form.post = Boolean.TRUE.equals(post)
                        || (post instanceof Number && ((Number) post).intValue() != 0)
                        || "true".equals(post) || "post".equalsIgnoreCase(String.valueOf(post));
                    form.action = item.optString(1, "");
                    JSONArray fields = item.optJSONArray(2);
                    if (fields != null) for (int j = 0; j < fields.length(); j++) {
                        JSONArray kv = fields.optJSONArray(j);
                        if (kv != null) form.fields.add(new String[]{
                            kv.optString(0, ""), kv.optString(1, "")});
                    }
                }
                forms.add(form);
            }
        }
        dirty = true;
        rootFrag = null;
        requestLayout();
        invalidate();
    }

    private void buildTree(JSONArray visuals) {
        List<Node> parents = new ArrayList<>();
        parents.add(root);
        for (int i = 0; i < visuals.length(); i++) {
            JSONArray item = visuals.optJSONArray(i);
            if (item == null || item.length() == 0) continue;
            String type = item.optString(0, "");
            if ("c".equals(type)) {
                Object sel = item.opt(3);
                boolean selected = Boolean.TRUE.equals(sel)
                    || (sel instanceof Number && ((Number) sel).intValue() != 0)
                    || "1".equals(sel) || "true".equals(sel);
                parents.get(parents.size() - 1).choices.add(
                    new Choice(item.optString(1, ""), item.optString(2, ""), selected));
                continue;
            }
            int depth = Math.max(0, Math.min(400, (int) num(item, 1, 0)));
            while (parents.size() > depth + 1) parents.remove(parents.size() - 1);
            Node parent = parents.get(parents.size() - 1);
            if ("t".equals(type)) {
                parent.children.add(item.optString(2, ""));
            } else if ("b".equals(type)) {
                Node node = new Node(item);
                parent.children.add(node);
                parents.add(node);
            }
        }
    }

    /**
     * Entrega una imagen pedida vía Listener.loadImage. Repinta siempre y
     * remaqueta si el tamaño intrínseco cambia (o la imagen no existía).
     */
    public void imageReady(final String url, final Bitmap bitmap) {
        if (url == null) return;
        if (Looper.myLooper() != Looper.getMainLooper()) {
            post(() -> imageReady(url, bitmap));
            return;
        }
        if (bitmap == null) { invalidate(); return; }
        Bitmap old = imageCache.put(url, bitmap);
        boolean sizeChanged = old == null
            || old.getWidth() != bitmap.getWidth() || old.getHeight() != bitmap.getHeight();
        if (sizeChanged) {
            dirty = true;
            if (!layingOut) requestLayout();
        }
        invalidate();
    }

    private Bitmap ensureImage(String url) {
        if (url == null || url.isEmpty()) return null;
        Bitmap cached = imageCache.get(url);
        if (cached != null) return cached;
        if (listener == null || !imageRequested.add(url)) return null;
        try {
            Bitmap bitmap = listener.loadImage(url);
            if (bitmap != null) imageCache.put(url, bitmap);
            return bitmap;
        } catch (RuntimeException e) {
            return null;
        }
    }

    // ------------------------------------------------------------------
    // Parseo defensivo
    // ------------------------------------------------------------------

    private static String str(JSONArray a, int i) {
        Object v = a.opt(i);
        return v == null || v == JSONObject.NULL ? "" : String.valueOf(v);
    }
    private static double num(JSONArray a, int i, double fallback) {
        double v = a.optDouble(i, fallback);
        return Double.isNaN(v) || Double.isInfinite(v) ? fallback : v;
    }
    private static int color(JSONArray a, int i) { return (int) a.optLong(i, 0); }
    private static boolean flag(String flags, int i) {
        return i < flags.length() && flags.charAt(i) == '1';
    }
    private static String nameOf(JSONArray a, int i, String[] names, String fallback) {
        Object v = a.opt(i);
        if (v instanceof Number) {
            int n = ((Number) v).intValue();
            return n >= 0 && n < names.length ? names[n] : fallback;
        }
        String s = str(a, i);
        return s.isEmpty() ? fallback : s;
    }
    private static void quad(JSONArray a, float[] out) {
        if (a == null) return;
        for (int i = 0; i < 4 && i < a.length(); i++) {
            double v = a.optDouble(i, 0);
            out[i] = Double.isNaN(v) || Double.isInfinite(v) ? 0
                : clamp((float) v, -100000, 100000);
        }
    }
    private static float dim(JSONArray a, int i) {
        double v = a.optDouble(i, -1);
        return Double.isNaN(v) || Double.isInfinite(v) ? -1
            : clamp((float) v, -100000, 100000);
    }
    private static float edim(JSONArray a, int i, float fallback) {
        if (i >= a.length()) return fallback;
        double v = a.optDouble(i, fallback);
        return Double.isNaN(v) || Double.isInfinite(v) ? fallback
            : clamp((float) v, -100000, 100000);
    }
    private static float clamp(float v, float lo, float hi) {
        return Math.max(lo, Math.min(hi, v));
    }

    // ------------------------------------------------------------------
    // Fuentes y medida
    // ------------------------------------------------------------------

    private Typeface typeface(Node n) {
        int key = (n.pre ? 4 : 0) | (n.bold ? 2 : 0) | (n.italic ? 1 : 0);
        if (typefaces[key] == null) {
            int style = (n.bold ? Typeface.BOLD : 0) | (n.italic ? Typeface.ITALIC : 0);
            typefaces[key] = Typeface.create(
                n.pre ? Typeface.MONOSPACE : Typeface.SANS_SERIF, style);
        }
        return typefaces[key];
    }

    private void configureText(Paint paint, Node n) {
        paint.setTypeface(typeface(n));
        paint.setTextSize(Math.max(1, n.size));
        paint.setUnderlineText(n.under);
        paint.setStrikeThruText(n.strike);
        paint.setColor(n.fg);
    }

    private float measure(Node n, String text) {
        if (text.isEmpty() || n.size <= 0) return 0;
        String key = null;
        if (text.length() <= 160) {
            key = n.size + "|" + (n.bold ? 1 : 0) + (n.italic ? 1 : 0) + (n.pre ? 1 : 0)
                + "|" + text;
            Float cached = measureCache.get(key);
            if (cached != null) return cached;
        }
        configureText(textPaint, n);
        float width = textPaint.measureText(text);
        if (key != null) {
            if (measureCache.size() >= 16000) measureCache.clear();
            measureCache.put(key, width);
        }
        return width;
    }

    private float linespace(Node n) {
        configureText(textPaint, n);
        Paint.FontMetrics fm = textPaint.getFontMetrics();
        return Math.max(1, fm.descent - fm.ascent);
    }

    private static float offset(String align, float free) {
        if (free <= 0) return 0;
        if ("Center".equals(align)) return free * 0.5f;
        if ("Right".equals(align) || "FloatRight".equals(align)) return free;
        return 0;
    }
    private static float offset(int align, float free) {
        if (free <= 0) return 0;
        return align == 1 ? free * 0.5f : align == 2 ? free : 0;
    }

    // ------------------------------------------------------------------
    // Layout (port de Layout.layout / flow / flex / place_absolutes)
    // ------------------------------------------------------------------

    private void relayout(float widthCss) {
        boxes = 0;
        fragments = 0;
        layoutError = null;
        layingOut = true;
        try {
            rootFrag = layout(root, Math.max(1, widthCss), false, null, null, cssHeight);
        } catch (RuntimeException | StackOverflowError e) {
            rootFrag = null;
            layoutError = "Demasiadas cajas en una vista";
        } finally {
            layingOut = false;
        }
        layoutWidth = widthCss;
        dirty = false;
        hits.clear();
        contentHeight = rootFrag == null ? cssHeight : rootFrag.h;
        if (rootFrag != null) {
            float[] bottom = {contentHeight};
            collectHits(rootFrag, 0, 0, bottom);
            contentHeight = Math.max(contentHeight, bottom[0]);
        }
    }

    /**
     * Resuelve el ancho de contenido antes de medir descendientes y el
     * alto después. forced/forcedH/parentH son null si no aplican.
     */
    private Frag layout(Node n, float available, boolean shrink,
                        Float forced, Float forcedH, Float parentH) {
        if (++boxes > 75000) throw new IllegalStateException("Demasiadas cajas");
        float sc = spacingScale;
        float mt = n.margin[0] * sc, mr = n.margin[1] * sc;
        float mb = n.margin[2] * sc, ml = n.margin[3] * sc;
        float pt = (n.padding[0] + n.bws[0]) * sc, pr = (n.padding[1] + n.bws[1]) * sc;
        float pb = (n.padding[2] + n.bws[2]) * sc, pl = (n.padding[3] + n.bws[3]) * sc;
        float dx = pl + pr, dy = pt + pb;
        float extent = Math.max(1, available - ml - mr - dx);
        float constraint = n.maxp < 0 ? n.maxw : available * n.maxp / 100;
        if (constraint >= 0)
            extent = Math.min(extent, Math.max(1, constraint - (n.borderBox ? dx : 0)));
        float explicit = n.wp < 0 ? n.w : available * n.wp / 100;
        Float width;
        if (forced != null) width = Math.max(1, forced - ml - mr - dx);
        else if (explicit >= 0)
            width = Math.min(extent, Math.max(0, explicit - (n.borderBox ? dx : 0)));
        else width = null;
        float vh = parentH != null ? parentH : cssHeight;
        Float height;
        if (forcedH != null) height = Math.max(0, forcedH - dy);
        else if (n.h >= 0) height = Math.max(0, n.h - (n.borderBox ? dy : 0));
        else if (n.hp >= 0 && vh > 0)
            height = Math.max(0, vh * n.hp / 100 - (n.borderBox ? dy : 0));
        else height = null;
        float cap = width == null ? extent : width;
        boolean fit = width == null && (shrink || !n.block() || !"None".equals(n.flt));
        Frag box = new Frag(n);
        float intrinsic, naturalH;
        if (n.isControl()) {
            if ("hidden".equals(n.kind)) {
                intrinsic = 0; naturalH = 0;
            } else if (n.isCheckable()) {
                intrinsic = 16; naturalH = 16;
            } else {
                String text = !n.label.isEmpty() ? n.label : n.value;
                intrinsic = n.isButton() ? measure(n, text) : 150;
                naturalH = linespace(n);
                if (n.isButton() && text.isEmpty() && !n.children.isEmpty()) {
                    float[] size = flow(box, cap, true, height);
                    intrinsic = size[0]; naturalH = size[1];
                }
                if ("select".equals(n.tag)) {
                    float widest = 0;
                    for (Choice c : n.choices) widest = Math.max(widest, measure(n, c.label));
                    intrinsic = widest + 32;
                    naturalH = Math.max(18, naturalH);
                }
                if ("textarea".equals(n.tag)) naturalH *= 2;
            }
        } else if ("img".equals(n.tag) || "svg".equals(n.tag) || "video".equals(n.tag)) {
            Bitmap photo = "svg".equals(n.tag) ? null : ensureImage(n.url);
            float iw, ih;
            if (photo != null) { iw = photo.getWidth(); ih = photo.getHeight(); }
            else if ("video".equals(n.tag)) { iw = 320; ih = 180; }
            else if ("svg".equals(n.tag)) { iw = n.view[2]; ih = n.view[3]; }
            else {
                iw = measure(n, n.label);
                ih = n.label.isEmpty() ? 0 : linespace(n);
            }
            intrinsic = (height == null || ih == 0) ? iw : height * iw / ih;
            float usedW = width == null ? Math.min(cap, intrinsic) : width;
            naturalH = iw > 0 ? usedW * ih / iw : ih;
        } else if ("Flex".equals(n.display) || "InlineFlex".equals(n.display)
                || "Grid".equals(n.display) || "Row".equals(n.display)) {
            float[] size = flex(box, cap, height, fit);
            intrinsic = size[0]; naturalH = size[1];
        } else {
            float[] size = flow(box, cap, fit, height);
            intrinsic = size[0]; naturalH = size[1];
        }
        if (width == null) width = fit ? Math.min(extent, intrinsic) : extent;
        float minimum = Math.max(0, n.minw - (n.borderBox ? dx : 0));
        if (n.minPct > -99999) minimum = Math.max(minimum, available * n.minPct / 100);
        box.cw = Math.min(extent, Math.max(width, minimum));
        box.ch = height == null ? naturalH : height;
        if (n.minh > 0) box.ch = Math.max(box.ch, n.minh - (n.borderBox ? dy : 0));
        if (n.maxh > -99999)
            box.ch = Math.min(box.ch, Math.max(0, n.maxh - (n.borderBox ? dy : 0)));
        box.left = ml + pl;
        box.top = mt + pt;
        for (int i = 0; i < 4; i++) {
            box.mar[i] = n.margin[i] * sc;
            box.pad[i] = n.padding[i] * sc;
            box.bws[i] = n.bws[i] * sc;
        }
        box.w = Math.max(0, box.cw + dx + ml + mr);
        box.h = Math.max(0, box.ch + dy + mt + mb);
        return box;
    }

    private void placeAbsolutes(Frag box, float cap, Float height) {
        for (Object child : box.node.children) {
            if (!(child instanceof Node)) continue;
            Node c = (Node) child;
            if (!c.absolute() || c.gone()) continue;
            Frag f = layout(c, cap, true, null, null, height);
            float top = c.inset[0], right = c.inset[1], bottom = c.inset[2], left = c.inset[3];
            float tp = c.insetPct[0], rp = c.insetPct[1], bp = c.insetPct[2], lp = c.insetPct[3];
            float h = height != null ? height : box.ch;
            float x = left > -99999 ? left
                : lp > -99999 ? cap * lp / 100
                : right > -99999 ? cap - right - f.w
                : rp > -99999 ? cap - cap * rp / 100 - f.w : 0;
            float y = top > -99999 ? top
                : tp > -99999 ? h * tp / 100
                : bottom > -99999 ? h - bottom - f.h
                : bp > -99999 ? h - h * bp / 100 - f.h : 0;
            box.place(f, x, y);
        }
    }

    /** Fila de flujo: partes con su x, ancho usado, top, alto y alineación. */
    private static final class Row {
        final List<Frag> parts = new ArrayList<>();
        final List<Float> xs = new ArrayList<>();
        float width, top, height;
        String align;
    }

    /** Estado del flujo inline de un nodo (port de Layout.flow). */
    private final class Flow {
        final Node n;
        final float cap, leading;
        final boolean fit;
        final Float height;
        final Frag box;
        final List<Row> rows = new ArrayList<>();
        List<Frag> line = new ArrayList<>();
        List<Float> lineX = new ArrayList<>();
        float used, y, widest, space;

        Flow(Frag box, float cap, boolean fit, Float height) {
            this.box = box; this.n = box.node; this.cap = cap;
            this.fit = fit; this.height = height;
            this.leading = n.line >= 0 ? n.line : linespace(n);
        }

        void flush(float blank) {
            float h = blank;
            for (Frag part : line) h = Math.max(h, part.h);
            if (!line.isEmpty()) {
                Row row = new Row();
                row.parts.addAll(line); row.xs.addAll(lineX);
                row.width = used; row.top = y; row.height = h; row.align = n.align;
                rows.add(row);
            }
            widest = Math.max(widest, used);
            y += h;
            used = 0; space = 0;
            line = new ArrayList<>(); lineX = new ArrayList<>();
        }

        void inline(Frag part) {
            if (++fragments > 100000)
                throw new IllegalStateException("Demasiados fragmentos");
            if (!line.isEmpty() && !n.nowrap && used + space + part.w > cap + 0.1f)
                flush(0);
            if (!line.isEmpty()) used += space;
            space = 0;
            lineX.add(used);
            line.add(part);
            used += part.w;
        }

        /** Parte una palabra que no cabe en el ancho disponible. */
        void word(String text) {
            int start = 0;
            while (start < text.length()) {
                int limit = Math.min(text.length() - start, 2048);
                int end = Math.min(limit, Math.max(1, (int) (cap / Math.max(n.size, 1)) + 1));
                while (end < limit && measure(n, text.substring(start, start + end)) < cap)
                    end = Math.min(limit, end * 2);
                int lo = measure(n, text.substring(start, start + end)) <= cap ? end : 1;
                int hi = end;
                while (lo < hi) {
                    int mid = (lo + hi + 1) / 2;
                    if (measure(n, text.substring(start, start + mid)) <= cap) lo = mid;
                    else hi = mid - 1;
                }
                String piece = text.substring(start, start + lo);
                inline(new Frag(n, measure(n, piece), leading, piece));
                start += lo;
            }
        }

        void text(String child) {
            if (n.size <= 0) return;
            if (n.pre) {
                String[] parts = child.split("\n", -1);
                for (int i = 0; i < parts.length; i++) {
                    if (i > 0) flush(leading);
                    if (!parts[i].isEmpty()) word(parts[i].replace("\t", "        "));
                }
                return;
            }
            int i = 0;
            while (i < child.length()) {
                boolean ws = isSpace(child.charAt(i));
                int j = i + 1;
                while (j < child.length() && isSpace(child.charAt(j)) == ws) j++;
                if (ws) space = measure(n, " ");
                else word(child.substring(i, j));
                i = j;
            }
        }

        float[] run() {
            for (Object child : n.children) {
                if (child instanceof String) { text((String) child); continue; }
                Node c = (Node) child;
                if (c.gone() || c.absolute()) continue;
                if ("br".equals(c.tag)) {
                    flush(c.line >= 0 ? c.line : leading);
                } else if (!"None".equals(c.flt) && c.block()) {
                    // Floats consecutivos comparten fila (cabecera Google:
                    // Gmail/Images + rejilla/Sign in a la derecha).
                    flush(0);
                    Frag part = layout(c, cap, true, null, null, height);
                    String align = "Float" + c.flt;
                    Row last = rows.isEmpty() ? null : rows.get(rows.size() - 1);
                    if (last != null && align.equals(last.align)
                            && Math.abs(last.top + last.height - y) < 0.1f) {
                        rows.remove(rows.size() - 1);
                        y = last.top;
                        last.xs.add(last.width);
                        last.parts.add(part);
                        last.width += part.w;
                        last.height = Math.max(last.height, part.h);
                        rows.add(last);
                        widest = Math.max(widest, last.width);
                        y += last.height;
                    } else {
                        Row row = new Row();
                        row.xs.add(0f); row.parts.add(part);
                        row.width = part.w; row.top = y; row.height = part.h;
                        row.align = align;
                        rows.add(row);
                        widest = Math.max(widest, part.w);
                        y += part.h;
                    }
                } else {
                    Frag part = layout(c, cap, fit || !c.block(), null, null, height);
                    if (c.block()) {
                        flush(0);
                        String align = n.align;
                        if (c.autoL || c.autoR)
                            align = c.autoL && c.autoR ? "Center" : c.autoL ? "Right" : "Left";
                        Row row = new Row();
                        row.xs.add(0f); row.parts.add(part);
                        row.width = part.w; row.top = y; row.height = part.h;
                        row.align = align;
                        rows.add(row);
                        widest = Math.max(widest, part.w);
                        y += part.h;
                    } else {
                        inline(part);
                    }
                }
            }
            flush(0);
            float actual = fit ? Math.min(cap, widest) : cap;
            for (Row row : rows) {
                float start = offset(row.align, actual - row.width);
                for (int i = 0; i < row.parts.size(); i++) {
                    Frag part = row.parts.get(i);
                    box.place(part, start + row.xs.get(i),
                        row.top + (row.height - part.h) / 2);
                }
            }
            // Los absolutos pintan sobre el contenido en flujo (overlays).
            placeAbsolutes(box, cap, y);
            return new float[]{widest, y};
        }
    }

    private static boolean isSpace(char c) {
        return c == ' ' || c == '\t' || c == '\r' || c == '\n' || c == '\f';
    }

    private float[] flow(Frag box, float cap, boolean fit, Float height) {
        return new Flow(box, cap, fit, height).run();
    }

    private static int orderOf(Object child) {
        return child instanceof Node ? ((Node) child).order : 0;
    }

    private String descendantText(Node n) {
        StringBuilder out = new StringBuilder();
        List<Object> stack = new ArrayList<>(n.children);
        while (!stack.isEmpty()) {
            Object item = stack.remove(stack.size() - 1);
            if (item instanceof String) out.append(item).append(' ');
            else stack.addAll(((Node) item).children);
        }
        return out.toString().trim();
    }

    /**
     * Suelo min-content recursivo: lo más estrecho que una caja puede
     * encoger sin recortar texto ni iconos. El shrink flex para aquí.
     * Port de web_floor del glue de Asteroid.
     */
    private float floorOf(Node n, float scale) {
        if (n.gone()) return 0;
        float spacing = (n.padding[1] + n.padding[3] + n.bws[1] + n.bws[3]
            + Math.max(0, n.margin[1]) + Math.max(0, n.margin[3])) * scale;
        float inner;
        if (n.isControl()) {
            if ("hidden".equals(n.kind)) return 0;
            if (n.isCheckable()) inner = 16;
            else if ("select".equals(n.tag)) {
                float widest = 0;
                for (Choice c : n.choices) widest = Math.max(widest, measure(n, c.label));
                inner = widest + 32;
            } else {
                String text = !n.label.isEmpty() ? n.label : n.value;
                inner = !text.isEmpty()
                    ? measure(n, text) + (n.isButton() ? 0 : n.size * 1.5f)
                    : childrenFloor(n, scale);
            }
        } else if ("svg".equals(n.tag) || "img".equals(n.tag) || "video".equals(n.tag)) {
            inner = n.w >= 0 ? n.w : "svg".equals(n.tag) ? n.view[2] : 24;
        } else {
            inner = childrenFloor(n, scale);
        }
        return inner + spacing;
    }

    private float childrenFloor(Node n, float scale) {
        float sum = 0, max = 0;
        boolean anyBlock = false;
        for (Object c : n.children) {
            float f;
            if (c instanceof String) {
                String text = ((String) c).trim();
                f = text.isEmpty() ? 0 : measure(n, text);
            } else {
                Node child = (Node) c;
                if (child.absolute()) continue;
                anyBlock |= child.block();
                f = floorOf(child, scale);
            }
            sum += f;
            max = Math.max(max, f);
        }
        boolean row = ("Flex".equals(n.display) || "InlineFlex".equals(n.display))
            && !n.column;
        return row || !anyBlock ? sum : max;
    }

    /** Espaciado horizontal recursivo (márgenes+padding+borde). */
    private float spacingOf(Node n, float scale) {
        if (n.gone()) return 0;
        float total = (Math.max(0, n.margin[1]) + Math.max(0, n.margin[3])
            + n.padding[1] + n.padding[3] + n.bws[1] + n.bws[3]) * scale;
        for (Object c : n.children)
            if (c instanceof Node && !((Node) c).absolute())
                total += spacingOf((Node) c, scale);
        return total;
    }

    /** Flex fila/columna, grid simple y filas de tabla (port de Layout.flex). */
    private float[] flex(Frag box, float cap, Float height, boolean fit) {
        Node n = box.node;
        boolean row = "Row".equals(n.display);
        List<Object> children = new ArrayList<>();
        for (Object c : n.children) {
            if (c instanceof String) {
                if (!((String) c).trim().isEmpty()) children.add(c);
            } else if (!((Node) c).gone() && !((Node) c).absolute()) {
                children.add(c);
            }
        }
        if ("Grid".equals(n.display)) {
            List<Frag> frags = new ArrayList<>();
            for (Object c : children) {
                if (c instanceof String) {
                    String text = ((String) c).trim();
                    frags.add(new Frag(n, measure(n, text), linespace(n), text));
                } else {
                    frags.add(layout((Node) c, cap, true, null, null, height));
                }
            }
            if (frags.isEmpty()) { placeAbsolutes(box, cap, height); return new float[]{0, 0}; }
            float w = 0, h = 0;
            for (Frag f : frags) { w = Math.max(w, f.w); h += f.h; }
            h += n.gap * (frags.size() - 1);
            float totalH = height != null ? height : h;
            float pos = offset(n.justify, Math.max(0, totalH - h));
            for (Frag f : frags) {
                box.place(f, offset(n.items, (fit ? w : cap) - f.w), pos);
                pos += f.h + n.gap;
            }
            placeAbsolutes(box, cap, height);
            return new float[]{w, h};
        }
        Collections.sort(children,
            (a, b) -> Integer.compare(orderOf(a), orderOf(b)));
        List<Frag> frags = new ArrayList<>();
        for (Object c : children) {
            if (c instanceof String) {
                String text = ((String) c).trim();
                frags.add(new Frag(n, measure(n, text), linespace(n), text));
            } else if (row && ((Node) c).wp >= 0) {
                frags.add(null);
            } else {
                frags.add(layout((Node) c, cap, !n.column || n.items != 0,
                    null, null, height));
            }
        }
        if (frags.isEmpty()) { placeAbsolutes(box, cap, height); return new float[]{0, 0}; }
        float gap = n.gap * spacingScale;
        float gaps = gap * (frags.size() - 1);
        float savedScale = spacingScale;
        if (row) {
            // Reparte el espacio restante entre celdas con porcentaje; en
            // ventanas estrechas protege su texto encogiendo también las
            // celdas intrínsecas.
            float flexSum = 0, fixed = 0;
            for (int i = 0; i < children.size(); i++) {
                if (frags.get(i) == null) flexSum += ((Node) children.get(i)).wp;
                else fixed += frags.get(i).w;
            }
            float remaining = Math.max(0, cap - fixed - gaps);
            if (flexSum > 0 && remaining < Math.min(cap * 0.35f, 245))
                remaining = Math.min(cap * 0.35f, 245);
            for (int i = 0; i < children.size(); i++) {
                Object c = children.get(i);
                Frag f = frags.get(i);
                if (f == null) {
                    float size = remaining * ((Node) c).wp / Math.max(1, flexSum);
                    frags.set(i, layout((Node) c, size, false, size, null, height));
                } else if (fixed > cap - remaining && fixed > 0 && c instanceof Node) {
                    float size = (cap - remaining - gaps) * f.w / fixed;
                    frags.set(i, layout((Node) c, size, false, size, null, height));
                }
            }
        }
        if (!row && !n.column && !n.wrap && !fit && spacingScale > 0.25f) {
            float total0 = gaps;
            for (Frag f : frags) if (f != null) total0 += f.w;
            if (total0 > cap) {
                float spacing = 0;
                for (Object c : children)
                    if (c instanceof Node) spacing += spacingOf((Node) c, spacingScale);
                if (spacing > 0) {
                    float factor = Math.max(0.25f / spacingScale,
                        Math.min(1f, 1f - (total0 - cap) / spacing));
                    if (factor < 0.999f) {
                        spacingScale *= factor;
                        for (int i = 0; i < children.size(); i++) {
                            Object c = children.get(i);
                            if (c instanceof Node && frags.get(i) != null)
                                frags.set(i, layout((Node) c, cap,
                                    !n.column || n.items != 0, null, null, height));
                        }
                    }
                }
            }
        }
        if (!row && !n.column && n.wrap && !fit) {
            // Antes de partir en líneas, encoger como en nowrap si los
            // suelos min-content caben en una línea: la medida de texto
            // de la VM es más ancha que la de la página y hacía saltar
            // «IMÁGENES» a segunda línea en la cabecera de Google.
            float totalW = gaps;
            for (Frag f : frags) totalW += f.w;
            if (totalW > cap) {
                float shrinkable = 0, floors = gaps;
                float[] floor = new float[frags.size()];
                for (int i = 0; i < frags.size(); i++) {
                    Object c = children.get(i);
                    if (c instanceof Node && ((Node) c).shrink > 0) {
                        Node node = (Node) c;
                        floor[i] = Math.max(node.minw, floorOf(node, spacingScale));
                        shrinkable += Math.max(0, frags.get(i).w - floor[i]);
                    } else {
                        floor[i] = frags.get(i).w;
                    }
                    floors += floor[i];
                }
                if (shrinkable > 0 && floors <= cap + 1) {
                    float excess = totalW - cap;
                    for (int i = 0; i < frags.size(); i++) {
                        Object c = children.get(i);
                        if (!(c instanceof Node) || ((Node) c).shrink <= 0)
                            continue;
                        float cut = excess * Math.max(0, frags.get(i).w - floor[i])
                            / shrinkable;
                        float size = Math.max(floor[i], frags.get(i).w - cut);
                        if (size < frags.get(i).w)
                            frags.set(i, layout((Node) c, size, false, size,
                                null, height));
                    }
                }
            }
            List<List<Integer>> lines = new ArrayList<>();
            List<Integer> line = new ArrayList<>();
            float used = 0;
            for (int i = 0; i < frags.size(); i++) {
                if (!line.isEmpty() && used + gap + frags.get(i).w > cap + 1) {
                    lines.add(line); line = new ArrayList<>(); used = 0;
                }
                if (!line.isEmpty()) used += gap;
                used += frags.get(i).w;
                line.add(i);
            }
            if (!line.isEmpty()) lines.add(line);
            if (lines.size() > 1) {
                float y = 0, widest = 0;
                for (List<Integer> lineIdx : lines) {
                    float lw = gap * (lineIdx.size() - 1), lh = 0;
                    for (int i : lineIdx) {
                        lw += frags.get(i).w;
                        lh = Math.max(lh, frags.get(i).h);
                    }
                    widest = Math.max(widest, lw);
                    float x = offset(n.justify < 3 ? n.justify : 0, cap - lw);
                    float extraGap = 0;
                    if (n.justify >= 3 && lineIdx.size() > 1) {
                        extraGap = (cap - lw) / (lineIdx.size()
                            + (n.justify == 3 ? -1 : n.justify == 4 ? 1 : 0));
                        x = extraGap * (n.justify == 4 ? 1 : n.justify == 5 ? 0.5f : 0);
                    }
                    for (int i : lineIdx) {
                        Object c = children.get(i);
                        int align = c instanceof Node && ((Node) c).alignSelf != 0
                            ? ((Node) c).alignSelf : n.items;
                        box.place(frags.get(i), x,
                            y + offset(align, lh - frags.get(i).h));
                        x += frags.get(i).w + gap + extraGap;
                    }
                    y += lh + gap;
                }
                placeAbsolutes(box, cap, height);
                return new float[]{widest, y - gap};
            }
        }
        if (!row && !n.column) {
            float total = 0, grow = 0;
            for (int i = 0; i < frags.size(); i++) {
                total += frags.get(i).w;
                if (children.get(i) instanceof Node) grow += ((Node) children.get(i)).grow;
            }
            if (grow > 0 && !fit && total + gaps < cap) {
                float free = cap - total - gaps;
                for (int i = 0; i < frags.size(); i++) {
                    if (children.get(i) instanceof Node && ((Node) children.get(i)).grow > 0) {
                        Node c = (Node) children.get(i);
                        float size = frags.get(i).w + free * c.grow / grow;
                        frags.set(i, layout(c, size, false, size, null, height));
                    }
                }
                total = 0;
                for (Frag f : frags) total += f.w;
            }
            if (total + gaps > cap && total > 0) {
                float excess = total + gaps - cap;
                // Primero absorben los items con flex-grow: son la parte
                // flexible de la fila (el centro de la píldora de
                // Google), no los iconos fijos de los lados.
                float growWidth = 0;
                for (int i = 0; i < frags.size(); i++)
                    if (children.get(i) instanceof Node
                            && ((Node) children.get(i)).grow > 0
                            && ((Node) children.get(i)).shrink > 0)
                        growWidth += frags.get(i).w;
                if (growWidth > 0 && excess > 0) {
                    for (int i = 0; i < frags.size() && excess > 0; i++) {
                        if (!(children.get(i) instanceof Node)) continue;
                        Node c = (Node) children.get(i);
                        if (c.grow <= 0 || c.shrink <= 0) continue;
                        float cut = Math.min(excess,
                            excess * frags.get(i).w / growWidth);
                        float size = Math.max(0, frags.get(i).w - cut);
                        if (size < frags.get(i).w) {
                            frags.set(i, layout(c, size, false, size, null, height));
                            excess -= cut;
                        }
                    }
                }
                // El resto encoge en proporción a su holgura sobre el
                // suelo min-content recursivo, nunca recortando texto.
                float slack = 0;
                float[] floors = new float[frags.size()];
                for (int i = 0; i < frags.size(); i++) {
                    if (!(children.get(i) instanceof Node)) continue;
                    Node c = (Node) children.get(i);
                    floors[i] = Math.max(c.minw, floorOf(c, spacingScale));
                    if (c.minPct > -99999)
                        floors[i] = Math.max(floors[i], cap * c.minPct / 100);
                    if (c.shrink > 0 && c.grow <= 0)
                        slack += Math.max(0, frags.get(i).w - floors[i]);
                }
                if (slack > 0 && excess > 0) {
                    for (int i = 0; i < frags.size(); i++) {
                        if (!(children.get(i) instanceof Node)) continue;
                        Node c = (Node) children.get(i);
                        if (c.shrink <= 0 || c.grow > 0) continue;
                        float cut = excess
                            * Math.max(0, frags.get(i).w - floors[i]) / slack;
                        float size = Math.max(floors[i], frags.get(i).w - cut);
                        if (size < frags.get(i).w)
                            frags.set(i, layout(c, size, false, size, null, height));
                    }
                }
            }
        }
        float w, h, free;
        if (n.column) {
            float grow = 0, h0 = gaps;
            for (int i = 0; i < frags.size(); i++) {
                h0 += frags.get(i).h;
                if (children.get(i) instanceof Node) grow += ((Node) children.get(i)).grow;
            }
            if (grow > 0 && height != null && h0 < height) {
                float freeH = height - h0;
                for (int i = 0; i < frags.size(); i++) {
                    if (children.get(i) instanceof Node && ((Node) children.get(i)).grow > 0) {
                        Node c = (Node) children.get(i);
                        frags.set(i, layout(c, cap, n.items != 0, null,
                            frags.get(i).h + freeH * c.grow / grow, height));
                    }
                }
            }
            w = 0; h = gaps;
            for (Frag f : frags) { w = Math.max(w, f.w); h += f.h; }
            free = Math.max(0, (height != null ? height : h) - h);
        } else {
            w = gaps; h = 0;
            for (Frag f : frags) { w += f.w; h = Math.max(h, f.h); }
            free = fit ? 0 : Math.max(0, cap - w);
        }
        float pos = offset(n.justify, free);
        if (n.justify >= 3 && frags.size() > 1) {
            float extra = free / (frags.size()
                + (n.justify == 3 ? -1 : n.justify == 4 ? 1 : 0));
            gap += extra;
            pos = extra * (n.justify == 4 ? 1 : n.justify == 5 ? 0.5f : 0);
        }
        for (int i = 0; i < frags.size(); i++) {
            Frag f = frags.get(i);
            Object c = children.get(i);
            if (n.column) {
                int align = c instanceof Node && ((Node) c).alignSelf != 0
                    ? ((Node) c).alignSelf : n.items;
                box.place(f, offset(align, (fit ? w : cap) - f.w), pos);
                pos += f.h + gap;
            } else {
                int align = row
                    ? (c instanceof Node && ((Node) c).valign != 0
                        ? ((Node) c).valign : n.valign)
                    : (c instanceof Node && ((Node) c).alignSelf != 0
                        ? ((Node) c).alignSelf : n.items);
                float cross = (height != null ? height : h) - f.h;
                float y = align == 1 ? cross / 2 : offset(align, cross);
                box.place(f, pos, y);
                pos += f.w + gap;
            }
        }
        spacingScale = savedScale;
        placeAbsolutes(box, cap, height);
        return new float[]{w, h};
    }

    // ------------------------------------------------------------------
    // Medida y pintado
    // ------------------------------------------------------------------

    @Override protected void onMeasure(int widthSpec, int heightSpec) {
        float density = density();
        int widthSize = MeasureSpec.getSize(widthSpec);
        float widthCss = widthSize > 0 ? widthSize / density : cssWidth;
        if (dirty || rootFrag == null || Math.abs(widthCss - layoutWidth) > 0.5f)
            relayout(widthCss);
        int measuredW = widthSize > 0 ? widthSize : Math.round(cssWidth * density);
        int measuredH = (int) Math.ceil(Math.max(contentHeight, cssHeight) * density);
        setMeasuredDimension(resolveSize(measuredW, widthSpec),
            resolveSize(measuredH, heightSpec));
    }

    @Override protected void onDraw(Canvas canvas) {
        float density = density();
        if (rootFrag == null && layoutError == null)
            relayout(getWidth() > 0 ? getWidth() / density : cssWidth);
        canvas.save();
        canvas.scale(density, density);
        fillPaint.setStyle(Paint.Style.FILL);
        fillPaint.setColor(pageBackground);
        canvas.drawRect(0, 0, getWidth() / density, getHeight() / density, fillPaint);
        if (rootFrag != null) {
            currentCanvas = canvas;
            try {
                paint(rootFrag, 0, 0);
            } finally {
                currentCanvas = null;
            }
        } else if (layoutError != null) {
            Node msg = new Node();
            msg.fg = 0xff202530;
            configureText(textPaint, msg);
            canvas.drawText(layoutError, 16, 32, textPaint);
        }
        canvas.restore();
    }

    /** Desplazamiento visual: translate + position:relative/sticky. */
    private float shiftX(Node n, Frag box) {
        float dx = n.translateX + box.w * n.translatePctX / 100;
        if (n.position == 1 || n.position == 4) {
            if (n.inset[3] > -99999) dx += n.inset[3];
            else if (n.insetPct[3] > -99999) dx += box.w * n.insetPct[3] / 100;
            else if (n.inset[1] > -99999) dx -= n.inset[1];
            else if (n.insetPct[1] > -99999) dx -= box.w * n.insetPct[1] / 100;
        }
        return dx;
    }
    private float shiftY(Node n, Frag box) {
        float dy = n.translateY + box.h * n.translatePctY / 100;
        if (n.position == 1 || n.position == 4) {
            if (n.inset[0] > -99999) dy += n.inset[0];
            else if (n.insetPct[0] > -99999) dy += box.h * n.insetPct[0] / 100;
            else if (n.inset[2] > -99999) dy -= n.inset[2];
            else if (n.insetPct[2] > -99999) dy -= box.h * n.insetPct[2] / 100;
        }
        return dy;
    }

    /** Hijos en orden de pintado: absolutos al final, z-index si lo hay. */
    private List<Frag> orderedChildren(Frag box) {
        boolean anyZ = false;
        for (Frag child : box.children) if (child.node.z != 0) { anyZ = true; break; }
        if (!anyZ) return box.children;
        List<Frag> ordered = new ArrayList<>(box.children);
        Collections.sort(ordered,
            (a, b) -> Integer.compare(a.node.z, b.node.z));
        return ordered;
    }

    private void collectHits(Frag box, float parentX, float parentY, float[] bottom) {
        Node n = box.node;
        float x = parentX + box.x, y = parentY + box.y;
        if (box.text != null) return;
        x += shiftX(n, box);
        y += shiftY(n, box);
        float left = x + box.mar[3], top = y + box.mar[0];
        float w = box.w - box.mar[3] - box.mar[1];
        float h = box.h - box.mar[0] - box.mar[2];
        bottom[0] = Math.max(bottom[0], top + h);
        boolean link = "a".equals(n.tag) && !n.url.isEmpty();
        if ((link || n.isControl()) && w > 0 && h > 0 && !"hidden".equals(n.kind)) {
            Hit hit = new Hit();
            hit.rect.set(left, top, left + w, top + h);
            hit.node = n;
            hit.link = link ? n.url : null;
            hits.add(hit);
        }
        float contentX = x + box.left, contentY = y + box.top;
        for (Frag child : orderedChildren(box))
            collectHits(child, contentX, contentY, bottom);
    }

    private void paint(Frag box, float parentX, float parentY) {
        Node n = box.node;
        if (box.text != null) {
            if (box.h > 0 && n.size > 0 && (n.fg >>> 24) != 0) {
                configureText(textPaint, n);
                Paint.FontMetrics fm = textPaint.getFontMetrics();
                float baseline = parentY + box.y + box.h / 2 - (fm.ascent + fm.descent) / 2;
                parentX += box.x;
                canvasDrawText(parentX, baseline, box.text);
            }
            return;
        }
        if (n.opacity < 1) {
            int save = currentCanvas.saveLayerAlpha(null,
                Math.round(n.opacity * 255));
            paintNode(box, parentX, parentY);
            currentCanvas.restoreToCount(save);
        } else {
            paintNode(box, parentX, parentY);
        }
    }

    // Canvas en curso durante onDraw (paint es recursivo y monohilo UI).
    private Canvas currentCanvas;
    private void canvasDrawText(float x, float baseline, String text) {
        currentCanvas.drawText(text, x, baseline, textPaint);
    }

    private void paintNode(Frag box, float parentX, float parentY) {
        Node n = box.node;
        Canvas canvas = currentCanvas;
        float x = parentX + box.x + shiftX(n, box);
        float y = parentY + box.y + shiftY(n, box);
        float left = x + box.mar[3], top = y + box.mar[0];
        float w = box.w - box.mar[3] - box.mar[1];
        float h = box.h - box.mar[0] - box.mar[2];
        float contentX = x + box.left, contentY = y + box.top;
        boolean control = n.isControl();
        boolean iconButton = control && n.isButton() && !box.children.isEmpty();

        if (w > 0 && h > 0) {
            int bg = n.bg;
            if (control && !iconButton && (bg >>> 24) == 0)
                bg = n.isButton() ? 0xfff3f5f8 : Color.WHITE;
            // Sombra suave: rectángulos redondeados expandidos con alfa
            // decreciente, como en el pintor de escritorio.
            if ((n.shadowColor >>> 24) != 0) {
                int steps = Math.max(1, Math.min(8, Math.round(n.shadowBlur)));
                int alpha = n.shadowColor >>> 24;
                fillPaint.setStyle(Paint.Style.FILL);
                for (int i = steps; i >= 1; i--) {
                    int a = Math.max(1, Math.round(alpha * (steps - i + 1f)
                        / (steps * (steps + 1) / 2f)));
                    fillPaint.setColor((a << 24) | (n.shadowColor & 0xffffff));
                    drawRound(canvas, left + n.shadowDx - i, top + n.shadowDy - i,
                        w + 2 * i, h + 2 * i, n.radius + i, fillPaint);
                }
            }
            if ((bg >>> 24) != 0 && !n.isCheckable()) {
                fillPaint.setStyle(Paint.Style.FILL);
                fillPaint.setColor(bg);
                drawRound(canvas, left, top, w, h, n.radius, fillPaint);
            }
            if (!n.bgImage.isEmpty() && box.cw > 0 && box.ch > 0) {
                Bitmap image = ensureImage(n.bgImage);
                if (image != null) drawBitmapClipped(canvas, image,
                    contentX, contentY, box.cw, box.ch, n.radius);
            }
        }

        if (control && !iconButton) {
            drawControl(n, left, top, w, h, contentX, contentY, box);
        } else if ("svg".equals(n.tag)) {
            drawSvg(n, contentX, contentY, box);
        } else if ("video".equals(n.tag)) {
            drawVideo(n, contentX, contentY, box);
        } else if ("img".equals(n.tag)) {
            Bitmap image = ensureImage(n.url);
            if (image != null && box.cw > 0 && box.ch > 0) {
                drawBitmapClipped(canvas, image, contentX, contentY,
                    box.cw, box.ch, n.radius);
            } else if (!n.label.isEmpty() && box.cw > 0 && box.ch > 0) {
                configureText(textPaint, n);
                drawCentered(canvas, ellipsize(n, n.label, box.cw),
                    contentX + box.cw / 2, contentY + box.ch / 2);
            }
        } else {
            if ("li".equals(n.tag)) {
                configureText(textPaint, n);
                Paint.FontMetrics fm = textPaint.getFontMetrics();
                canvas.drawText("\u2022", contentX - 11 - measure(n, "\u2022") / 2,
                    contentY + n.size / 2 - (fm.ascent + fm.descent) / 2, textPaint);
            }
            int save = -1;
            if (n.overflow && box.cw > 0 && box.ch > 0) {
                save = canvas.save();
                if (n.radius >= 1) {
                    Path clip = new Path();
                    clip.addRoundRect(new RectF(left, top, left + w, top + h),
                        Math.min(n.radius, Math.min(w, h) / 2),
                        Math.min(n.radius, Math.min(w, h) / 2), Path.Direction.CW);
                    canvas.clipPath(clip);
                } else {
                    canvas.clipRect(left, top, left + w, top + h);
                }
            }
            for (Frag child : orderedChildren(box)) paint(child, contentX, contentY);
            if (save >= 0) canvas.restoreToCount(save);
        }

        float bw = Math.max(Math.max(box.bws[0], box.bws[1]),
            Math.max(box.bws[2], box.bws[3]));
        if (bw > 0 && w > 0 && h > 0 && !n.isCheckable()
                && (n.border >>> 24) != 0) {
            if (box.bws[0] == box.bws[1] && box.bws[1] == box.bws[2]
                    && box.bws[2] == box.bws[3]) {
                strokePaint.setStyle(Paint.Style.STROKE);
                strokePaint.setStrokeWidth(bw);
                strokePaint.setColor(n.border);
                float inset = bw / 2;
                drawRound(canvas, left + inset, top + inset,
                    w - bw, h - bw, Math.max(0, n.radius - inset), strokePaint);
            } else {
                // Borde por lados: solo los lados con ancho (p. ej. el
                // subrayado azul de la pestaña TODO de Google, que no
                // es un rectángulo entero).
                fillPaint.setStyle(Paint.Style.FILL);
                fillPaint.setColor(n.border);
                if (box.bws[0] > 0)
                    canvas.drawRect(left, top, left + w, top + box.bws[0], fillPaint);
                if (box.bws[2] > 0)
                    canvas.drawRect(left, top + h - box.bws[2], left + w,
                        top + h, fillPaint);
                if (box.bws[3] > 0)
                    canvas.drawRect(left, top, left + box.bws[3], top + h, fillPaint);
                if (box.bws[1] > 0)
                    canvas.drawRect(left + w - box.bws[1], top, left + w,
                        top + h, fillPaint);
            }
        }
    }

    private void drawRound(Canvas canvas, float x, float y, float w, float h,
                           float radius, Paint paint) {
        if (w <= 0 || h <= 0) return;
        float r = Math.min(radius, Math.min(w, h) / 2);
        if (r < 1) canvas.drawRect(x, y, x + w, y + h, paint);
        else canvas.drawRoundRect(x, y, x + w, y + h, r, r, paint);
    }

    private void drawBitmapClipped(Canvas canvas, Bitmap image, float x, float y,
                                   float w, float h, float radius) {
        RectF dst = new RectF(x, y, x + w, y + h);
        if (radius >= 1) {
            int save = canvas.save();
            Path clip = new Path();
            float r = Math.min(radius, Math.min(w, h) / 2);
            clip.addRoundRect(dst, r, r, Path.Direction.CW);
            canvas.clipPath(clip);
            canvas.drawBitmap(image, null, dst, bitmapPaint);
            canvas.restoreToCount(save);
        } else {
            canvas.drawBitmap(image, null, dst, bitmapPaint);
        }
    }

    private void drawSvg(Node n, float x, float y, Frag box) {
        float vw = Math.max(0.001f, n.view[2]), vh = Math.max(0.001f, n.view[3]);
        float scale = Math.min(box.cw / vw, box.ch / vh);
        float tx = x + (box.cw - vw * scale) / 2 - n.view[0] * scale;
        float ty = y + (box.ch - vh * scale) / 2 - n.view[1] * scale;
        fillPaint.setStyle(Paint.Style.FILL);
        for (Object[] entry : n.paths) {
            int fillArgb = (Integer) entry[0];
            if ((fillArgb >>> 24) == 0)
                fillArgb = (n.fill >>> 24) != 0 ? n.fill : n.fg;
            fillPaint.setColor(fillArgb);
            Path path = new Path();
            path.setFillType(Path.FillType.EVEN_ODD);
            @SuppressWarnings("unchecked")
            List<float[]> subs = (List<float[]>) entry[1];
            for (float[] coords : subs) {
                path.moveTo(tx + coords[0] * scale, ty + coords[1] * scale);
                for (int i = 2; i + 1 < coords.length; i += 2)
                    path.lineTo(tx + coords[i] * scale, ty + coords[i + 1] * scale);
                path.close();
            }
            currentCanvas.drawPath(path, fillPaint);
        }
    }

    private void drawVideo(Node n, float x, float y, Frag box) {
        Canvas canvas = currentCanvas;
        float w = Math.max(1, box.cw), h = Math.max(1, box.ch);
        fillPaint.setStyle(Paint.Style.FILL);
        fillPaint.setColor(Color.BLACK);
        canvas.drawRect(x, y, x + w, y + h, fillPaint);
        Bitmap poster = ensureImage(n.url);
        if (poster != null)
            canvas.drawBitmap(poster, null, new RectF(x, y, x + w, y + h), bitmapPaint);
        boolean controls = n.kind.contains("controls");
        String blocked = n.media.isEmpty() ? n.name : "";
        float barH = controls || !blocked.isEmpty() ? Math.min(38, h / 3) : 0;
        // Botón de play central sobre el póster.
        float cx = x + w / 2, cy = y + (h - barH) / 2;
        float r = Math.min(34, Math.max(12, (h - barH) / 3));
        fillPaint.setColor(0xb3000000);
        canvas.drawCircle(cx, cy, r, fillPaint);
        Path triangle = new Path();
        triangle.moveTo(cx - r * 0.35f, cy - r * 0.5f);
        triangle.lineTo(cx - r * 0.35f, cy + r * 0.5f);
        triangle.lineTo(cx + r * 0.55f, cy);
        triangle.close();
        fillPaint.setColor(Color.WHITE);
        canvas.drawPath(triangle, fillPaint);
        Node white = new Node();
        white.size = 12; white.fg = Color.WHITE;
        if (!blocked.isEmpty()) {
            float msgY = y + h - barH - 30;
            fillPaint.setColor(Color.BLACK);
            canvas.drawRect(x, msgY, x + w, y + h - barH, fillPaint);
            configureText(textPaint, white);
            String msg = blocked.length() > 110 ? blocked.substring(0, 110) : blocked;
            Paint.FontMetrics fm = textPaint.getFontMetrics();
            canvas.drawText(ellipsize(white, msg, w - 24), x + 12,
                msgY + 15 - (fm.ascent + fm.descent) / 2, textPaint);
        }
        if (barH > 0) {
            float by = y + h - barH;
            fillPaint.setColor(Color.BLACK);
            canvas.drawRect(x, by, x + w, y + h, fillPaint);
            white.size = 15;
            configureText(textPaint, white);
            Paint.FontMetrics fm = textPaint.getFontMetrics();
            float baseline = by + barH / 2 - (fm.ascent + fm.descent) / 2;
            canvas.drawText("\u25b6", x + 14, baseline, textPaint);
            float trackX1 = x + 52, trackX2 = Math.max(trackX1, x + w - 118);
            float trackY = by + barH / 2;
            fillPaint.setColor(0xff606060);
            canvas.drawRect(trackX1, trackY - 2, trackX2, trackY + 2, fillPaint);
            white.size = 12;
            configureText(textPaint, white);
            fm = textPaint.getFontMetrics();
            String time = "0:00 / " + formatDuration(n.value);
            canvas.drawText(time, x + w - 10 - measure(white, time),
                by + barH / 2 - (fm.ascent + fm.descent) / 2, textPaint);
        }
    }

    private static String formatDuration(String value) {
        try {
            int total = Math.max(0, Math.round(Float.parseFloat(value)));
            return (total / 60) + ":" + String.format("%02d", total % 60);
        } catch (RuntimeException e) {
            return "0:00";
        }
    }

    private String ellipsize(Node n, String text, float maxWidth) {
        if (maxWidth <= 0 || measure(n, text) <= maxWidth) return text;
        configureText(textPaint, n);
        float ellipsis = measure(n, "\u2026");
        int count = textPaint.breakText(text, true,
            Math.max(0, maxWidth - ellipsis), null);
        return text.substring(0, Math.max(0, count)) + "\u2026";
    }

    private void drawCentered(Canvas canvas, String text, float cx, float cy) {
        Paint.FontMetrics fm = textPaint.getFontMetrics();
        canvas.drawText(text, cx - textPaint.measureText(text) / 2,
            cy - (fm.ascent + fm.descent) / 2, textPaint);
    }

    private void drawControl(Node n, float left, float top, float w, float h,
                             float contentX, float contentY, Frag box) {
        Canvas canvas = currentCanvas;
        if ("hidden".equals(n.kind) || w < 1 || h < 1) return;
        if (n.isCheckable()) {
            float s = Math.min(16, Math.min(w, h));
            float x = left + (w - s) / 2, y = top + (h - s) / 2;
            boolean isChecked = checked.contains(checkKey(n));
            fillPaint.setStyle(Paint.Style.FILL);
            fillPaint.setColor(isChecked ? 0xff1a73e8 : Color.WHITE);
            if ("radio".equals(n.kind)) canvas.drawCircle(x + s / 2, y + s / 2, s / 2, fillPaint);
            else drawRound(canvas, x, y, s, s, 3, fillPaint);
            strokePaint.setStyle(Paint.Style.STROKE);
            strokePaint.setStrokeWidth(1.5f);
            strokePaint.setColor(isChecked ? 0xff1a73e8 : 0xff80868b);
            if ("radio".equals(n.kind))
                canvas.drawCircle(x + s / 2, y + s / 2, s / 2 - 0.75f, strokePaint);
            else drawRound(canvas, x + 0.75f, y + 0.75f, s - 1.5f, s - 1.5f, 3, strokePaint);
            if (isChecked) {
                strokePaint.setColor(Color.WHITE);
                strokePaint.setStrokeWidth(2);
                if ("radio".equals(n.kind)) {
                    fillPaint.setColor(Color.WHITE);
                    canvas.drawCircle(x + s / 2, y + s / 2, s / 5, fillPaint);
                } else {
                    Path tick = new Path();
                    tick.moveTo(x + s * 0.22f, y + s * 0.52f);
                    tick.lineTo(x + s * 0.42f, y + s * 0.72f);
                    tick.lineTo(x + s * 0.78f, y + s * 0.3f);
                    canvas.drawPath(tick, strokePaint);
                }
            }
            return;
        }
        configureText(textPaint, n);
        if (n.isButton()) {
            String text = !n.label.isEmpty() ? n.label : n.value;
            drawCentered(canvas, ellipsize(n, text, Math.max(0, w - 8)),
                left + w / 2, top + h / 2);
            return;
        }
        int save = canvas.save();
        canvas.clipRect(contentX, contentY, contentX + box.cw, contentY + box.ch);
        if ("select".equals(n.tag)) {
            String text = n.choices.isEmpty() ? ""
                : n.choices.get(selectedIndex(n)).label;
            Paint.FontMetrics fm = textPaint.getFontMetrics();
            canvas.drawText(ellipsize(n, text, Math.max(0, box.cw - 24)),
                contentX + 2, contentY + box.ch / 2 - (fm.ascent + fm.descent) / 2,
                textPaint);
            canvas.drawText("\u25be",
                contentX + box.cw - measure(n, "\u25be") - 4,
                contentY + box.ch / 2 - (fm.ascent + fm.descent) / 2, textPaint);
        } else if ("textarea".equals(n.tag)) {
            String value = currentValue(n);
            boolean placeholder = value.isEmpty();
            String text = placeholder ? n.label : value;
            if (placeholder) textPaint.setColor(0xff757575);
            if (placeholder) {
                // Placeholder de una línea: centrado si cabe entero
                // («Preguntarle a Google»), con elipsis si no. Partirlo
                // en dos líneas lo dejaba cortado por el borde inferior.
                Paint.FontMetrics fm = textPaint.getFontMetrics();
                float textW = measure(n, text);
                if (textW <= box.cw - 4) {
                    canvas.drawText(text, contentX + (box.cw - textW) / 2,
                        contentY + box.ch / 2 - (fm.ascent + fm.descent) / 2,
                        textPaint);
                } else {
                    canvas.drawText(ellipsize(n, text, Math.max(0, box.cw - 4)),
                        contentX + 2,
                        contentY + box.ch / 2 - (fm.ascent + fm.descent) / 2,
                        textPaint);
                }
                canvas.restoreToCount(save);
                return;
            }
            float leading = n.line >= 0 ? n.line : linespace(n);
            float y = contentY;
            for (String paragraph : text.split("\n", -1)) {
                String rest = paragraph;
                do {
                    int count = rest.isEmpty() ? 0
                        : textPaint.breakText(rest, true, Math.max(1, box.cw - 4), null);
                    if (count <= 0 && !rest.isEmpty()) count = 1;
                    Paint.FontMetrics fm = textPaint.getFontMetrics();
                    canvas.drawText(rest.substring(0, count), contentX + 2,
                        y + leading / 2 - (fm.ascent + fm.descent) / 2, textPaint);
                    rest = rest.substring(count);
                    y += leading;
                } while (!rest.isEmpty() && y < contentY + box.ch);
                if (y >= contentY + box.ch) break;
            }
        } else {
            String value = currentValue(n);
            boolean placeholder = value.isEmpty();
            String text = placeholder ? n.label
                : "password".equals(n.kind) ? repeat("\u2022", value.length()) : value;
            if (placeholder) textPaint.setColor(0xff757575);
            Paint.FontMetrics fm = textPaint.getFontMetrics();
            canvas.drawText(text, contentX + 2,
                contentY + box.ch / 2 - (fm.ascent + fm.descent) / 2, textPaint);
        }
        canvas.restoreToCount(save);
    }

    private static String repeat(String s, int count) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < count; i++) out.append(s);
        return out.toString();
    }

    // ------------------------------------------------------------------
    // Valores de controles y formularios
    // ------------------------------------------------------------------

    private String editKey(Node n) { return n.form + "\n" + n.name; }
    private String checkKey(Node n) { return n.form + "\n" + n.name + "\n" + n.value; }

    private String currentValue(Node n) {
        String value = edited.get(editKey(n));
        if (value != null) return value;
        if ("select".equals(n.tag)) {
            if (n.choices.isEmpty()) return "";
            return n.choices.get(selectedIndex(n)).value;
        }
        return n.value;
    }

    private int selectedIndex(Node n) {
        String value = edited.get(editKey(n));
        if (value != null) {
            for (int i = 0; i < n.choices.size(); i++)
                if (n.choices.get(i).value.equals(value)) return i;
        }
        int selected = 0;
        for (int i = 0; i < n.choices.size(); i++)
            if (n.choices.get(i).selected) selected = i;
        return selected;
    }

    private static String encodeField(String value) {
        try {
            return URLEncoder.encode(value, "UTF-8");
        } catch (UnsupportedEncodingException e) {
            return value;
        }
    }

    /** Construye la URL de envío: action + campos + valores editados. */
    private void submitForm(int formIndex, Node submitter) {
        if (listener == null || formIndex < 0 || formIndex >= forms.size()) return;
        Form form = forms.get(formIndex);
        List<String[]> params = new ArrayList<>();
        for (String[] field : form.fields) params.add(new String[]{field[0], field[1]});
        List<String> keys = new ArrayList<>(edited.keySet());
        Collections.sort(keys);
        for (String key : keys) {
            int split = key.indexOf('\n');
            if (split < 0 || !key.substring(0, split).equals(String.valueOf(formIndex)))
                continue;
            String name = key.substring(split + 1);
            if (name.isEmpty()) continue;
            String value = edited.get(key);
            boolean replaced = false;
            for (String[] param : params) {
                if (param[0].equals(name)) { param[1] = value; replaced = true; break; }
            }
            if (!replaced && !value.isEmpty()) params.add(new String[]{name, value});
        }
        if (submitter != null && !submitter.name.isEmpty())
            params.add(new String[]{submitter.name, submitter.value});
        StringBuilder query = new StringBuilder();
        for (String[] param : params) {
            if (query.length() > 0) query.append('&');
            query.append(encodeField(param[0])).append('=').append(encodeField(param[1]));
        }
        String action = form.action;
        int cut = action.length();
        int q = action.indexOf('?'), hash = action.indexOf('#');
        if (q >= 0) cut = Math.min(cut, q);
        if (hash >= 0) cut = Math.min(cut, hash);
        String url = action.substring(0, cut)
            + (query.length() > 0 ? "?" + query : "");
        listener.onSubmit(url);
    }

    private void resetForm(int formIndex) {
        String prefix = formIndex + "\n";
        edited.keySet().removeIf(key -> key.startsWith(prefix));
        checked.removeIf(key -> key.startsWith(prefix));
        invalidate();
    }

    // ------------------------------------------------------------------
    // Taps y diálogos
    // ------------------------------------------------------------------

    @Override public boolean performClick() { return super.performClick(); }

    @Override public boolean onTouchEvent(MotionEvent event) {
        float density = density();
        float x = event.getX() / density, y = event.getY() / density;
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                downX = x; downY = y; downTime = event.getEventTime();
                return true;
            case MotionEvent.ACTION_UP: {
                float slop = ViewConfiguration.get(getContext())
                    .getScaledTouchSlop() / density;
                if (Math.abs(x - downX) <= slop * 2 && Math.abs(y - downY) <= slop * 2
                        && event.getEventTime() - downTime < 1000) {
                    for (int i = hits.size() - 1; i >= 0; i--) {
                        Hit hit = hits.get(i);
                        if (hit.rect.contains(x, y)) {
                            performClick();
                            activate(hit);
                            break;
                        }
                    }
                }
                return true;
            }
            case MotionEvent.ACTION_CANCEL:
                return true;
            default:
                return super.onTouchEvent(event);
        }
    }

    private void activate(Hit hit) {
        Node n = hit.node;
        if (n.isControl()) {
            if ("disabled".equals(n.kind) || "hidden".equals(n.kind)) return;
            if ("select".equals(n.tag)) { showSelectDialog(n); return; }
            if (n.isCheckable()) {
                String key = checkKey(n);
                if (checked.remove(key)) edited.put(editKey(n), "");
                else {
                    checked.add(key);
                    edited.put(editKey(n), n.value.isEmpty() ? "on" : n.value);
                }
                invalidate();
                return;
            }
            if (n.isButton()) {
                if ("submit".equals(n.kind)) submitForm(n.form, n);
                else if ("reset".equals(n.kind)) resetForm(n.form);
                return;
            }
            showInputDialog(n);
        } else if (hit.link != null && listener != null) {
            listener.onNavigate(hit.link);
        }
    }

    private void showInputDialog(final Node n) {
        final EditText input = new EditText(getContext());
        boolean multiline = "textarea".equals(n.tag);
        input.setText(currentValue(n));
        input.setHint(n.label);
        input.setSelection(input.getText().length());
        if (multiline) {
            input.setSingleLine(false);
            input.setMinLines(3);
            input.setInputType(InputType.TYPE_CLASS_TEXT
                | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
        } else {
            input.setSingleLine(true);
            int type = InputType.TYPE_CLASS_TEXT;
            if ("password".equals(n.kind))
                type |= InputType.TYPE_TEXT_VARIATION_PASSWORD;
            else if ("email".equals(n.kind))
                type |= InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS;
            else if ("url".equals(n.kind))
                type |= InputType.TYPE_TEXT_VARIATION_URI;
            else if ("tel".equals(n.kind)) type = InputType.TYPE_CLASS_PHONE;
            else if ("number".equals(n.kind))
                type = InputType.TYPE_CLASS_NUMBER
                    | InputType.TYPE_NUMBER_FLAG_DECIMAL
                    | InputType.TYPE_NUMBER_FLAG_SIGNED;
            else if ("search".equals(n.kind))
                type |= InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT;
            input.setInputType(type);
            input.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_GO);
        }
        boolean hasForm = n.form >= 0 && n.form < forms.size();
        new AlertDialog.Builder(getContext())
            .setTitle(n.label.isEmpty() ? n.name : n.label)
            .setView(input)
            .setPositiveButton(hasForm ? "Enviar" : "Aceptar", (dialog, which) -> {
                edited.put(editKey(n), input.getText().toString());
                if (hasForm) submitForm(n.form, null);
                else invalidate();
            })
            .setNegativeButton("Cancelar", null)
            .show();
    }

    private void showSelectDialog(final Node n) {
        if (n.choices.isEmpty()) return;
        String[] labels = new String[n.choices.size()];
        for (int i = 0; i < labels.length; i++) labels[i] = n.choices.get(i).label;
        new AlertDialog.Builder(getContext())
            .setTitle(n.label.isEmpty() ? n.name : n.label)
            .setSingleChoiceItems(labels, selectedIndex(n), (dialog, which) -> {
                edited.put(editKey(n), n.choices.get(which).value);
                dialog.dismiss();
                invalidate();
            })
            .setNegativeButton("Cancelar", null)
            .show();
    }
}
