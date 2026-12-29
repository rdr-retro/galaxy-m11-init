package es.raul.asteroid.inicio;

import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.SystemClock;
import android.text.format.DateFormat;
import android.view.HapticFeedbackConstants;
import android.view.MotionEvent;
import android.view.View;
import android.widget.Toast;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Locale;

/** Escritorio, dock, buscador y cajón de apps, dibujados en un solo lienzo. */
class HomeView extends View {
    static final int SEARCH_TOP = 16;
    private static final int LONG_PRESS = 450;

    // Qué está haciendo el dedo.
    private static final int NONE = 0;
    private static final int SHEET = 1;
    private static final int SCROLL = 2;
    private static final int PAGE = 3;
    private static final int DRAG = 4;
    private static final int IGNORE = 5;

    private final Apps mApps;
    private final HomeLayout mHost;
    /** Liquid Glass del sistema: el dock lo compone Asteroid. */
    private final boolean mGlass;
    private final float mDp;
    private final Paint mPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint mBitmap = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final Paint mText = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF mRect = new RectF();
    private final HashMap<String, String> mShort = new HashMap<String, String>();
    private final HashMap<String, String> mDrawerShort = new HashMap<String, String>();
    private final Typeface mMedium = Typeface.create("sans-serif-medium", Typeface.NORMAL);

    private int mSurface, mSurfaceHigh, mOnSurface, mOnVariant, mMenuColor, mDock, mDockStroke, mAccent, mPlate, mPlateAccent, mHandle;
    private int mTop, mBottom;

    // Medidas en píxeles.
    private float mIcon, mCellW, mGridLeft, mGridTop, mRowH, mDotsY, mDockY, mDockSide, mHomeBottom;
    private int mRows;
    // El cajón tiene sus propias columnas: en una pantalla ancha caben más.
    private float mDrawerIcon, mDrawerCellW, mDrawerTop, mDrawerRow;
    private int mDrawerColumns = Apps.COLUMNS;

    // Animaciones: valor actual, de dónde a dónde y desde cuándo.
    private float mSheet, mSheetFrom, mSheetTo;
    private long mSheetStart;
    private float mPage, mPageFrom, mPageTo;
    private long mPageStart;
    private float mScroll, mFling;
    private long mFlingLast;
    private long mPopupStart;

    private String mQuery = "";
    private ArrayList<Apps.App> mShown = new ArrayList<Apps.App>();

    // Dedo.
    private int mMode;
    private float mDownX, mDownY, mX, mY, mBase;
    private final float[] mPastX = new float[8];
    private final float[] mPastY = new float[8];
    private final long[] mPastT = new long[8];
    private int mPast;
    private Apps.App mPressed;
    private Apps.Item mPressedItem;
    private boolean mPressedDate;
    private boolean mSwallow;

    // Menú de un icono.
    private Apps.App mPopupApp;
    private Apps.Item mPopupItem;
    private final RectF mPopup = new RectF();
    private final ArrayList<Integer> mPopupRows = new ArrayList<Integer>();
    private int mPopupPressed = -1;

    // Icono que se está moviendo.
    private Apps.App mDragApp;
    private int mDragPage, mDragCell;
    private long mEdgeSince;

    private final Runnable mLongPress = new Runnable() {
        @Override
        public void run() {
            onLongPress();
        }
    };

    /** Prepara los iconos del cajón de uno en uno, sin prisa y sin estorbar al dedo. */
    private final Runnable mWarmUp = new Runnable() {
        @Override
        public void run() {
            for (int i = 0; i < mApps.all.size(); i++) {
                final Apps.App app = mApps.all.get(i);
                if (app.icon != null && app.icon.getWidth() == iconSize()) continue;
                if (mSheet == mSheetTo && mPage == mPageTo && mMode == NONE) {
                    mApps.icon(app, iconSize(), mPlate, mPlateAccent);
                    invalidate();
                }
                postDelayed(this, 30);
                return;
            }
        }
    };

    HomeView(Context context, HomeLayout host) {
        super(context);
        mHost = host;
        mDp = getResources().getDisplayMetrics().density;
        mGlass = context.getPackageManager()
                .hasSystemFeature("es.raul.asteroid.liquid_glass");
        mApps = new Apps(context);
        loadColors();
    }

    void loadColors() {
        final Context c = getContext();
        mSurface = c.getColor(R.color.surface);
        mSurfaceHigh = c.getColor(R.color.surface_high);
        mOnSurface = c.getColor(R.color.on_surface);
        mOnVariant = c.getColor(R.color.on_surface_variant);
        mMenuColor = c.getColor(R.color.menu);
        mDock = c.getColor(R.color.dock);
        mDockStroke = c.getColor(R.color.dock_stroke);
        mAccent = c.getColor(R.color.accent);
        mPlate = c.getColor(R.color.plate);
        mPlateAccent = c.getColor(R.color.plate_accent);
        mHandle = c.getColor(R.color.handle);
        mApps.forgetIcons();
        removeCallbacks(mWarmUp);
        postDelayed(mWarmUp, 300);
        invalidate();
    }

    void setBars(int top, int bottom) {
        mTop = top;
        mBottom = bottom;
        measureParts(getWidth(), getHeight());
        invalidate();
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldW, int oldH) {
        super.onSizeChanged(w, h, oldW, oldH);
        if (oldW != 0) {
            cancelTouch();
            closePopup();
        }
        measureParts(w, h);
        mScroll = Math.min(maxScroll(), mScroll);
    }

    private static float clamp(float v, float min, float max) {
        return Math.max(min, Math.min(max, v));
    }

    /** Reparte la pantalla. Los iconos crecen con el sitio que tienen. */
    private void measureParts(int w, int h) {
        if (w == 0 || h == 0) return;
        final float grid = Math.min(w - 24 * mDp, Apps.COLUMNS * 150 * mDp);
        mGridLeft = (w - grid) / 2;
        mCellW = grid / Apps.COLUMNS;
        mHomeBottom = h - mBottom;
        mGridTop = mTop + 84 * mDp;
        final float wide = clamp(mCellW * 2 / 3, 40 * mDp, 84 * mDp);
        // Sin buscador en el inicio: el dock baja hasta el margen inferior.
        float space = mHomeBottom - 73 * mDp - wide - mGridTop;
        final int natural = Math.max(2, Math.min(5, (int) (space / (84 * mDp))));
        final boolean changed = mApps.load(natural);
        // Si la pantalla mengua, las filas ocupadas se aprietan: no se pierde ninguna.
        mRows = Math.max(natural, mApps.rowsUsed());
        mIcon = Math.round(clamp(space / mRows - 28 * mDp, 28 * mDp, wide));
        mDockY = mHomeBottom - (37 * mDp + mIcon);
        mDockSide = Math.max(8 * mDp, mGridLeft - 8 * mDp);
        mDotsY = mDockY - 22 * mDp;
        space = mDotsY - 14 * mDp - mGridTop;
        mRowH = space / mRows;

        mDrawerColumns = (int) clamp((w - 24 * mDp) / (96 * mDp), Apps.COLUMNS, 10);
        mDrawerCellW = (w - 24 * mDp) / mDrawerColumns;
        mDrawerIcon = Math.round(clamp(mDrawerCellW * 2 / 3, 40 * mDp, 72 * mDp));
        mDrawerTop = mTop + (SEARCH_TOP + 52 + 16) * mDp;
        mDrawerRow = mDrawerIcon + 48 * mDp;

        mShort.clear();
        mDrawerShort.clear();
        if (changed) {
            filter();
            mPageTo = Math.min(mPageTo, mApps.pages() - 1);
            mPage = Math.min(mPage, mApps.pages() - 1);
        }
        if (mGlass) {
            mHost.placeDockGlass(Math.round(mDockSide), Math.round(mDockY - 12 * mDp),
                    Math.round(w - 2 * mDockSide), Math.round(mIcon + 24 * mDp));
        }
        removeCallbacks(mWarmUp);
        postDelayed(mWarmUp, 300);
        invalidate();
    }

    /** Un solo dibujo por icono, al mayor de los dos tamaños. */
    private int iconSize() {
        return (int) Math.max(mIcon, mDrawerIcon);
    }

    /** Margen del buscador del cajón: lo comparte el campo de texto. */
    static float searchSide(float width, float dp) {
        return Math.max(16 * dp, (width - 600 * dp) / 2);
    }

    void reload() {
        measureParts(getWidth(), getHeight());
    }

    void setQuery(String query) {
        final String plain = Apps.plain(query.trim());
        if (plain.equals(mQuery)) return;
        mQuery = plain;
        mScroll = 0;
        mFling = 0;
        filter();
        invalidate();
    }

    private void filter() {
        final ArrayList<Apps.App> starts = new ArrayList<Apps.App>();
        final ArrayList<Apps.App> rest = new ArrayList<Apps.App>();
        for (int i = 0; i < mApps.all.size(); i++) {
            final Apps.App app = mApps.all.get(i);
            if (app.key.startsWith(mQuery)) starts.add(app);
            else if (app.key.contains(mQuery)) rest.add(app);
        }
        starts.addAll(rest);
        mShown = starts;
    }

    void openFirst() {
        if (mQuery.length() > 0 && !mShown.isEmpty()) launch(mShown.get(0));
    }

    /** Vuelve al escritorio: cierra menú, cajón y, si ya estaba, a la primera página. */
    void goHome() {
        cancelTouch();
        if (mPopupApp != null) {
            closePopup();
        } else if (mSheetTo > 0) {
            sheetTo(0);
        } else {
            pageTo(0);
        }
    }

    // ---- animaciones ----

    private static float ease(float t) {
        final float u = 1 - Math.min(1, Math.max(0, t));
        return 1 - u * u * u;
    }

    private void sheetTo(float to) {
        mSheetFrom = mSheet;
        mSheetTo = to;
        mSheetStart = 0;
        if (to == 0) {
            mHost.showSearch(false);
        }
        invalidate();
    }

    private void pageTo(int to) {
        mPageFrom = mPage;
        mPageTo = to;
        mPageStart = 0;
        invalidate();
    }

    /** Avanza lo que se esté moviendo. Dice si queda algo por mover. */
    private boolean step(long now) {
        boolean more = false;
        // El reloj arranca con el primer fotograma: si tarda, no se come el gesto.
        if (mMode != SHEET && mSheet != mSheetTo) {
            if (mSheetStart == 0) mSheetStart = now;
            final float t = (now - mSheetStart) / 320f;
            mSheet = t >= 1 ? mSheetTo : mSheetFrom + (mSheetTo - mSheetFrom) * ease(t);
            if (mSheet == mSheetTo) {
                if (mSheet == 1) {
                    post(new Runnable() {
                        @Override
                        public void run() {
                            opened();
                        }
                    });
                } else {
                    mScroll = 0;
                }
            }
            more = true;
        }
        if (mMode != PAGE && mPage != mPageTo) {
            if (mPageStart == 0) mPageStart = now;
            final float t = (now - mPageStart) / 300f;
            mPage = t >= 1 ? mPageTo : mPageFrom + (mPageTo - mPageFrom) * ease(t);
            more = true;
        }
        if (mFling != 0) {
            final float dt = Math.min(48, now - mFlingLast);
            mFlingLast = now;
            mScroll += mFling * dt;
            mFling *= (float) Math.pow(0.996, dt);
            final float max = maxScroll();
            if (mScroll < 0 || mScroll > max || Math.abs(mFling) < 0.03f * mDp) {
                mScroll = Math.min(max, Math.max(0, mScroll));
                mFling = 0;
            }
            more = true;
        }
        if (mPopupApp != null && now - mPopupStart < 160) more = true;
        if (mDragApp != null) more |= dragEdges(now);
        return more;
    }

    private void opened() {
        if (mSheetTo != 1 || mSheet != 1) return;
        mHost.showSearch(true);
    }

    private float maxScroll() {
        final int rows = (mShown.size() + mDrawerColumns - 1) / mDrawerColumns;
        return Math.max(0, rows * mDrawerRow + 24 * mDp - (getHeight() - mBottom - mDrawerTop));
    }

    // ---- dibujo ----

    @Override
    protected void onDraw(Canvas canvas) {
        if (mRows == 0) return;
        final boolean more = step(SystemClock.uptimeMillis());
        if (mSheet < 1) drawHome(canvas);
        if (mSheet > 0) drawDrawer(canvas);
        if (mPopupApp != null) drawPopup(canvas);
        if (mDragApp != null) {
            final float size = mIcon * 1.15f;
            drawIcon(canvas, mDragApp, mX, mY - 12 * mDp, size, 235);
        }
        if (more) postInvalidateOnAnimation();
    }

    private void drawHome(Canvas canvas) {
        // El escritorio se desvanece y sube un poco al abrir el cajón.
        final int alpha = (int) (255 * Math.max(0, 1 - mSheet * 2.2f));
        if (alpha == 0) {
            if (mGlass) mHost.setDockGlass("", false);
            return;
        }
        final float up = -mSheet * 60 * mDp;
        final int w = getWidth();
        if (mGlass) {
            updateDockGlass(up);
        } else {
            drawDock(canvas, alpha, up);
        }
        mText.setShadowLayer(3 * mDp, 0, mDp, shade(0x99000000, alpha));
        mText.setTypeface(mMedium);
        mText.setTextAlign(Paint.Align.LEFT);
        mText.setTextSize(24 * mDp);
        mText.setColor(shade(0xFFFFFFFF, alpha));
        if (mDragApp != null) {
            drawRemove(canvas);
        } else {
            canvas.drawText(date(), mGridLeft + 12 * mDp, mTop + 48 * mDp + up, mText);
        }
        mText.setTypeface(mMedium);
        mText.setTextAlign(Paint.Align.CENTER);
        mText.setTextSize(12.5f * mDp);
        for (int i = 0; i < mApps.items.size(); i++) {
            final Apps.Item item = mApps.items.get(i);
            final float cx = cellX(item.page, item.cell);
            if (cx < -mCellW || cx > w + mCellW) continue;
            final float cy = cellY(item.page, item.cell) + up;
            drawIcon(canvas, item.app, cx, cy, item == mPressedItem ? mIcon * 0.9f : mIcon, alpha);
            if (item.page != Apps.DOCK) {
                mText.setColor(shade(0xFFFFFFFF, alpha));
                canvas.drawText(shorten(mShort, item.app.label, mCellW), cx, cy + mIcon / 2 + 17 * mDp, mText);
            }
        }
        mText.clearShadowLayer();
        if (mDragApp != null && mDragCell >= 0 && mApps.at(mDragPage, mDragCell) == null) {
            mPaint.setStyle(Paint.Style.STROKE);
            mPaint.setStrokeWidth(2 * mDp);
            mPaint.setColor(0xCCFFFFFF);
            canvas.drawCircle(cellX(mDragPage, mDragCell), cellY(mDragPage, mDragCell), mIcon / 2, mPaint);
            mPaint.setStyle(Paint.Style.FILL);
        }
        final int pages = pageCount();
        if (pages > 1) {
            for (int p = 0; p < pages; p++) {
                final float near = Math.max(0, 1 - Math.abs(mPage - p));
                mPaint.setColor(shade(0xFFFFFFFF, (int) (alpha * (0.45f + 0.55f * near))));
                canvas.drawCircle(w / 2f + (p - (pages - 1) / 2f) * 14 * mDp, mDotsY + up, (2.5f + near) * mDp, mPaint);
            }
        }
    }

    /**
     * Marca el dock como Liquid Glass del sistema: Asteroid compone el
     * cristal muestreando el fondo real y los iconos quedan sobre él,
     * nítidos, mediante discos fg (con huecos hole el disco bajo cada
     * icono se limpiaba por difusión y se veía una sombra difuminada
     * debajo de cada app, corrección de Raúl 2026-12-29). Variante
     * con desenfoque gaussiano ligero blur=3dp (orden de Raúl
     * 2026-12-29), como el botón con blur aprobado: cristal con
     * gaussiano encima sin perderlo, iconos fg nítidos por encima.
     * Al abrir el
     * cajón el cristal se funde antes de que
     * la hoja llegue al dock. Sin la feature no se marca nada y el
     * dock se pinta como siempre (Android normal).
     */
    private void updateDockGlass(float up) {
        final float fade = clamp(1 - mSheet * 6, 0, 1);
        final float alpha = Math.round(fade * 20) / 20f;
        if (alpha <= 0) {
            mHost.setDockGlass("", false);
            return;
        }
        final float left = mDockSide;
        final float top = mDockY - 12 * mDp;
        final StringBuilder tag = new StringBuilder(
                "asteroid:liquid-glass;shape=rounded;radius=28;interactive=1;clean=1;blur=3;alpha=");
        tag.append(alpha);
        for (int i = 0; i < mApps.items.size(); i++) {
            final Apps.Item item = mApps.items.get(i);
            if (item.page != Apps.DOCK) continue;
            final float r = mIcon / 2 * (item == mPressedItem ? 0.9f : 1);
            fg(tag, cellX(item.page, item.cell) - left,
                    cellY(item.page, item.cell) + up - top, r);
        }
        if (mDragApp != null) {
            fg(tag, mX - left, mY - 12 * mDp - top, mIcon * 1.15f / 2);
        }
        mHost.setDockGlass(tag.toString(), true);
    }

    private void fg(StringBuilder tag, float cx, float cy, float r) {
        tag.append(";fg=")
                .append(Math.round(cx / mDp * 2) / 2f).append(',')
                .append(Math.round(cy / mDp * 2) / 2f).append(',')
                .append(Math.round(r / mDp * 2) / 2f);
    }

    /** Caja del dock: cristal translúcido con borde suave, al estilo iOS/Material 3. */
    private void drawDock(Canvas canvas, int alpha, float up) {
        final float side = mDockSide;
        final float top = mDockY - 12 * mDp + up;
        final float bottom = mDockY + mIcon + 12 * mDp + up;
        final float radius = 28 * mDp;
        mPaint.setStyle(Paint.Style.FILL);
        // Sombra ligera: no dependemos de setShadowLayer para las formas.
        mRect.set(side, top + 4 * mDp, getWidth() - side, bottom + 4 * mDp);
        mPaint.setColor(shade(0x26000000, alpha));
        canvas.drawRoundRect(mRect, radius, radius, mPaint);
        // Fondo de la caja.
        mRect.set(side, top, getWidth() - side, bottom);
        mPaint.setColor(shade(mDock, alpha));
        canvas.drawRoundRect(mRect, radius, radius, mPaint);
        // Filete que la separa del wallpaper.
        mPaint.setStyle(Paint.Style.STROKE);
        mPaint.setStrokeWidth(1.2f * mDp);
        mPaint.setColor(shade(mDockStroke, alpha));
        canvas.drawRoundRect(mRect, radius, radius, mPaint);
        mPaint.setStyle(Paint.Style.FILL);
    }

    private void drawRemove(Canvas canvas) {
        final float cx = getWidth() / 2f;
        final boolean over = overRemove();
        mRect.set(cx - 76 * mDp, mTop + 16 * mDp, cx + 76 * mDp, mTop + 60 * mDp);
        mPaint.setColor(over ? 0xFFBA1A1A : 0x99000000);
        canvas.drawRoundRect(mRect, 22 * mDp, 22 * mDp, mPaint);
        mText.clearShadowLayer();
        mText.setTextAlign(Paint.Align.CENTER);
        mText.setTextSize(16 * mDp);
        canvas.drawText(getContext().getString(R.string.remove), cx, mTop + 43.5f * mDp, mText);
        mText.setShadowLayer(3 * mDp, 0, mDp, 0x99000000);
    }

    private void drawPill(Canvas canvas, float left, float top, float right, int color, int alpha) {
        mRect.set(left, top, right, top + 52 * mDp);
        mPaint.setColor(shade(color, alpha));
        canvas.drawRoundRect(mRect, 26 * mDp, 26 * mDp, mPaint);
        // Lupa.
        final float x = left + 27 * mDp;
        final float y = top + 25 * mDp;
        mPaint.setColor(shade(mAccent, alpha));
        mPaint.setStyle(Paint.Style.STROKE);
        mPaint.setStrokeWidth(2 * mDp);
        canvas.drawCircle(x, y, 5.5f * mDp, mPaint);
        canvas.drawLine(x + 4.2f * mDp, y + 4.2f * mDp, x + 9 * mDp, y + 9 * mDp, mPaint);
        mPaint.setStyle(Paint.Style.FILL);
        mText.setTypeface(Typeface.DEFAULT);
        mText.setTextAlign(Paint.Align.LEFT);
        mText.setTextSize(17 * mDp);
        mText.setColor(shade(mOnVariant, alpha));
    }

    private void drawDrawer(Canvas canvas) {
        final int w = getWidth();
        final int h = getHeight();
        final float y = (1 - mSheet) * h;
        final float corner = 28 * mDp * Math.min(1, (1 - mSheet) * 8);
        mPaint.setColor(mSurface);
        mRect.set(0, y, w, h + 40 * mDp);
        if (corner > 0) canvas.drawRoundRect(mRect, corner, corner, mPaint);
        else canvas.drawRect(0, 0, w, h, mPaint);
        // Tirador.
        mPaint.setColor(mHandle);
        mRect.set(w / 2f - 16 * mDp, y + mTop + 4 * mDp, w / 2f + 16 * mDp, y + mTop + 8 * mDp);
        canvas.drawRoundRect(mRect, 2 * mDp, 2 * mDp, mPaint);

        final float clip = y + mDrawerTop - 8 * mDp;
        canvas.save();
        canvas.clipRect(0, clip, w, h);
        final int first = Math.max(0, (int) (mScroll / mDrawerRow)) * mDrawerColumns;
        mText.setTypeface(Typeface.DEFAULT);
        mText.setTextAlign(Paint.Align.CENTER);
        mText.setTextSize(13 * mDp);
        mText.setColor(mOnSurface);
        for (int i = first; i < mShown.size(); i++) {
            final float cy = y + drawerY(i);
            if (cy - mDrawerIcon > h) break;
            final Apps.App app = mShown.get(i);
            final float cx = 12 * mDp + mDrawerCellW * (i % mDrawerColumns + 0.5f);
            drawIcon(canvas, app, cx, cy, app == mPressed && mPressedItem == null ? mDrawerIcon * 0.9f : mDrawerIcon, 255);
            canvas.drawText(shorten(mDrawerShort, app.label, mDrawerCellW), cx, cy + mDrawerIcon / 2 + 19 * mDp, mText);
        }
        if (mShown.isEmpty()) {
            mText.setColor(mOnVariant);
            mText.setTextSize(16 * mDp);
            canvas.drawText(getContext().getString(R.string.empty), w / 2f, y + mDrawerTop + 60 * mDp, mText);
        }
        canvas.restore();
        // ASTEROID tiñe la barra de navegación con la última fila de la app:
        // que sea siempre el fondo, no el icono que pase por ahí.
        mPaint.setColor(mSurface);
        canvas.drawRect(0, h - 1, w, h, mPaint);
        final float pill = y + mTop + SEARCH_TOP * mDp;
        final float side = searchSide(w, mDp);
        drawPill(canvas, side, pill, w - side, mSurfaceHigh, 255);
        // Lo que se escribe lo pinta el campo de verdad, que va encima.
        if (mHost.searchEmpty()) canvas.drawText(getContext().getString(R.string.search), side + 52 * mDp, pill + 32 * mDp, mText);
    }

    private void drawIcon(Canvas canvas, Apps.App app, float cx, float cy, float size, int alpha) {
        // Mientras cambia el tamaño vale el dibujo que haya; luego se rehace nítido.
        Bitmap icon = app.icon != null ? app.icon : mApps.icon(app, iconSize(), mPlate, mPlateAccent);
        // Las dos medidas en reposo, hechas una vez: escalar en cada imagen es caro.
        if (size != icon.getWidth() && (size == mIcon || size == mDrawerIcon)) icon = app.scaled(icon, (int) size);
        mBitmap.setAlpha(alpha);
        if (size == icon.getWidth()) {
            canvas.drawBitmap(icon, Math.round(cx - size / 2), Math.round(cy - size / 2), mBitmap);
        } else {
            mRect.set(cx - size / 2, cy - size / 2, cx + size / 2, cy + size / 2);
            canvas.drawBitmap(icon, null, mRect, mBitmap);
        }
    }

    private void drawPopup(Canvas canvas) {
        final float t = ease((SystemClock.uptimeMillis() - mPopupStart) / 160f);
        final int alpha = (int) (255 * t);
        mPaint.setColor(shade(0x33000000, alpha));
        mRect.set(mPopup.left - mDp, mPopup.top + mDp, mPopup.right + mDp, mPopup.bottom + 3 * mDp);
        canvas.drawRoundRect(mRect, 21 * mDp, 21 * mDp, mPaint);
        mPaint.setColor(shade(mMenuColor, alpha));
        canvas.drawRoundRect(mPopup, 20 * mDp, 20 * mDp, mPaint);
        mText.setTypeface(mMedium);
        mText.setTextAlign(Paint.Align.LEFT);
        mText.setTextSize(16 * mDp);
        mText.setColor(shade(mOnSurface, alpha));
        for (int i = 0; i < mPopupRows.size(); i++) {
            final float top = mPopup.top + (4 + 48 * i) * mDp;
            if (i == mPopupPressed) {
                mPaint.setColor(shade(mSurfaceHigh, alpha));
                mRect.set(mPopup.left + 4 * mDp, top, mPopup.right - 4 * mDp, top + 48 * mDp);
                canvas.drawRoundRect(mRect, 16 * mDp, 16 * mDp, mPaint);
            }
            canvas.drawText(getContext().getString(mPopupRows.get(i)), mPopup.left + 20 * mDp, top + 30 * mDp, mText);
        }
    }

    private static int shade(int color, int alpha) {
        return ((color >>> 24) * alpha / 255) << 24 | (color & 0xFFFFFF);
    }

    private String date() {
        final Locale locale = getResources().getConfiguration().getLocales().get(0);
        final String pattern = DateFormat.getBestDateTimePattern(locale, "EEEEdMMM");
        return DateFormat.format(pattern, System.currentTimeMillis()).toString();
    }

    /** Nombre recortado al ancho de su celda; se calcula una vez. */
    private String shorten(HashMap<String, String> done, String label, float cell) {
        String out = done.get(label);
        if (out != null) return out;
        final float max = cell - 8 * mDp;
        out = label;
        if (mText.measureText(label) > max) {
            int n = label.length() - 1;
            while (n > 1 && mText.measureText(label.substring(0, n).trim() + "…") > max) n--;
            out = label.substring(0, n).trim() + "…";
        }
        done.put(label, out);
        return out;
    }

    // ---- dónde está cada cosa ----

    private float columnX(int column) {
        return mGridLeft + mCellW * (column + 0.5f);
    }

    private float cellX(int page, int cell) {
        final float x = columnX(cell % Apps.COLUMNS);
        return page == Apps.DOCK ? x : x + (page - mPage) * getWidth();
    }

    private float cellY(int page, int cell) {
        if (page == Apps.DOCK) return mDockY + mIcon / 2;
        return mGridTop + mRowH * (cell / Apps.COLUMNS) + (mRowH - 20 * mDp) / 2;
    }

    private float drawerY(int index) {
        return mDrawerTop + index / mDrawerColumns * mDrawerRow + mDrawerRow / 2 - 10 * mDp - mScroll;
    }

    private int pageCount() {
        final int pages = mApps.pages();
        return mDragApp != null && pages < Apps.MAX_PAGES ? pages + 1 : pages;
    }

    private Apps.Item itemAt(float x, float y) {
        for (int i = 0; i < mApps.items.size(); i++) {
            final Apps.Item it = mApps.items.get(i);
            final float half = it.page == Apps.DOCK ? mIcon * 0.65f : mRowH / 2;
            if (Math.abs(x - cellX(it.page, it.cell)) < mCellW / 2 && Math.abs(y - cellY(it.page, it.cell) - (it.page == Apps.DOCK ? 0 : 10 * mDp)) < half) return it;
        }
        return null;
    }

    private Apps.App drawerAt(float x, float y) {
        if (y < mDrawerTop - 8 * mDp) return null;
        final int row = (int) ((y - mDrawerTop + mScroll) / mDrawerRow);
        final int column = Math.min(mDrawerColumns - 1, Math.max(0, (int) ((x - 12 * mDp) / mDrawerCellW)));
        final int i = row * mDrawerColumns + column;
        return i >= 0 && i < mShown.size() ? mShown.get(i) : null;
    }

    private boolean overRemove() {
        return mY < mTop + 72 * mDp;
    }

    // ---- dedo ----

    void touch(int action, float x, float y) {
        final long now = SystemClock.uptimeMillis();
        if (action == MotionEvent.ACTION_DOWN) down(x, y, now);
        else if (action == MotionEvent.ACTION_MOVE) move(x, y, now);
        else if (action == MotionEvent.ACTION_UP) up(x, y, now);
        else if (action == MotionEvent.ACTION_CANCEL) cancelTouch();
        invalidate();
    }

    private void remember(float x, float y, long now) {
        mPastX[mPast % 8] = x;
        mPastY[mPast % 8] = y;
        mPastT[mPast % 8] = now;
        mPast++;
    }

    /** Velocidad de los últimos 100 ms, en píxeles por ms. */
    private float speed(float[] past, float last, long now) {
        int oldest = -1;
        for (int i = Math.max(0, mPast - 8); i < mPast; i++) {
            // El último anterior a este toque cuenta aunque el equipo vaya lento.
            if (now - mPastT[i % 8] <= 100 || (i == mPast - 1 && now - mPastT[i % 8] <= 300)) {
                oldest = i % 8;
                break;
            }
        }
        if (oldest < 0 || now - mPastT[oldest] < 8) return 0;
        return (last - past[oldest]) / (now - mPastT[oldest]);
    }

    private void down(float x, float y, long now) {
        mDownX = mX = x;
        mDownY = mY = y;
        mPast = 0;
        remember(x, y, now);
        mMode = NONE;
        mSwallow = false;
        if (mPopupApp != null) {
            mPopupPressed = popupRow(x, y);
            if (mPopupPressed < 0) {
                closePopup();
                mSwallow = true;
            }
            return;
        }
        // Parar una inercia no abre la app que pase por debajo.
        if (mFling != 0) {
            mFling = 0;
            mSwallow = true;
        }
        if (mSheetTo > 0) {
            if (!mSwallow) mPressed = drawerAt(x, y);
        } else {
            mPressedItem = itemAt(x, y);
            mPressed = mPressedItem == null ? null : mPressedItem.app;
            mPressedDate = y > mTop && y < mTop + 68 * mDp;
        }
        if (mPressed != null) postDelayed(mLongPress, LONG_PRESS);
    }

    private void release() {
        removeCallbacks(mLongPress);
        mPressed = null;
        mPressedItem = null;
        mPressedDate = false;
        mPopupPressed = -1;
    }

    private void move(float x, float y, long now) {
        final float dx = x - mDownX;
        final float dy = y - mDownY;
        final float lastY = mY;
        mX = x;
        mY = y;
        remember(x, y, now);
        if (mMode == DRAG) {
            dragTarget();
            return;
        }
        if (mMode == NONE) {
            if (Math.max(Math.abs(dx), Math.abs(dy)) < 10 * mDp) return;
            if (mPopupApp != null && mPopupPressed < 0 && !mSwallow) {
                startDrag();
                return;
            }
            final boolean menu = mPopupApp != null;
            release();
            if (menu) {
                mMode = IGNORE;
                return;
            }
            final boolean vertical = Math.abs(dy) > Math.abs(dx);
            if (mSheetTo > 0) {
                if (!vertical) mMode = IGNORE;
                else mMode = mScroll <= 0 && dy > 0 && mQuery.length() == 0 ? SHEET : SCROLL;
                if (mMode == SCROLL) mHost.hideKeyboard();
            } else {
                mMode = vertical ? (dy < 0 ? SHEET : IGNORE) : PAGE;
            }
            if (mMode == SHEET && mSheetTo > 0) mHost.showSearch(false);
            mBase = mMode == SHEET ? mSheet : mPage;
            mDownX = x;
            mDownY = y;
            return;
        }
        if (mMode == SHEET) {
            mSheet = Math.min(1, Math.max(0, mBase - dy / getHeight()));
        } else if (mMode == SCROLL) {
            mScroll = Math.min(maxScroll(), Math.max(0, mScroll + lastY - y));
        } else if (mMode == PAGE) {
            final float last = mApps.pages() - 1;
            float page = mBase - dx / getWidth();
            // Al final de las páginas, el dedo tira pero cuesta.
            if (page < 0) page /= 4;
            if (page > last) page = last + (page - last) / 4;
            mPage = page;
        }
    }

    private void up(float x, float y, long now) {
        final int mode = mMode;
        mX = x;
        mY = y;
        mMode = NONE;
        if (mode == DRAG) {
            drop();
        } else if (mode == SHEET) {
            final float v = speed(mPastY, y, now) / mDp;
            final boolean open = Math.abs(v) > 0.3f ? v < 0 : mBase < 0.5f ? mSheet > 0.2f : mSheet > 0.8f;
            sheetTo(open ? 1 : 0);
        } else if (mode == SCROLL) {
            final float v = -speed(mPastY, y, now);
            if (Math.abs(v) > 0.1f * mDp) {
                mFling = Math.max(-4 * mDp, Math.min(4 * mDp, v));
                mFlingLast = now;
            }
        } else if (mode == PAGE) {
            final float v = speed(mPastX, x, now) / mDp;
            int to = Math.round(mPage);
            if (v < -0.3f) to = (int) Math.floor(mPage) + 1;
            if (v > 0.3f) to = (int) Math.ceil(mPage) - 1;
            pageTo(Math.max(0, Math.min(mApps.pages() - 1, to)));
        } else if (mode == NONE && !mSwallow) {
            tap();
        }
        release();
    }

    void cancelTouch() {
        final int mode = mMode;
        mMode = NONE;
        mDragApp = null;
        release();
        if (mode == SHEET) sheetTo(mSheet > 0.5f ? 1 : 0);
        if (mode == PAGE) pageTo(Math.max(0, Math.min(mApps.pages() - 1, Math.round(mPage))));
        invalidate();
    }

    private void tap() {
        if (mPopupApp != null) {
            // Al soltar tras la pulsación larga el menú se queda abierto.
            if (mPopupPressed >= 0) choose(mPopupRows.get(mPopupPressed));
        } else if (mPressed != null) {
            launch(mPressed);
        } else if (mPressedDate) {
            for (int i = 0; i < mApps.all.size(); i++) {
                if (mApps.all.get(i).component.getPackageName().equals("com.android.calendar")) launch(mApps.all.get(i));
            }
        }
    }

    private void launch(Apps.App app) {
        final Intent intent = new Intent(Intent.ACTION_MAIN);
        intent.addCategory(Intent.CATEGORY_LAUNCHER);
        intent.setComponent(app.component);
        intent.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED);
        mHost.hideKeyboard();
        start(intent);
    }

    private void start(Intent intent) {
        try {
            getContext().startActivity(intent);
        } catch (RuntimeException e) {
            Toast.makeText(getContext(), R.string.cannot_open, Toast.LENGTH_SHORT).show();
        }
    }

    // ---- menú de un icono ----

    private void onLongPress() {
        if (mMode != NONE || mPressed == null) return;
        performHapticFeedback(HapticFeedbackConstants.LONG_PRESS);
        final Apps.App app = mPressed;
        final Apps.Item item = mPressedItem;
        final float cx = item == null ? mDownX : cellX(item.page, item.cell);
        final float cy = item == null ? mDownY : cellY(item.page, item.cell);
        release();
        mPopupApp = app;
        mPopupItem = item;
        mPopupRows.clear();
        mPopupRows.add(item == null ? R.string.add : R.string.remove);
        if ((app.info.activityInfo.applicationInfo.flags & ApplicationInfo.FLAG_SYSTEM) == 0) mPopupRows.add(R.string.uninstall);
        final float w = 200 * mDp;
        final float h = (8 + 48 * mPopupRows.size()) * mDp;
        final float left = Math.min(getWidth() - w - 12 * mDp, Math.max(12 * mDp, cx - w / 2));
        final float above = cy - mIcon / 2 - 10 * mDp - h;
        final float top = above > mTop + 8 * mDp ? above : cy + mIcon / 2 + 28 * mDp;
        mPopup.set(left, top, left + w, top + h);
        mPopupStart = SystemClock.uptimeMillis();
        invalidate();
    }

    private void closePopup() {
        mPopupApp = null;
        mPopupItem = null;
        invalidate();
    }

    private int popupRow(float x, float y) {
        if (!mPopup.contains(x, y)) return -1;
        return Math.max(0, Math.min(mPopupRows.size() - 1, (int) ((y - mPopup.top - 4 * mDp) / (48 * mDp))));
    }

    private void choose(int what) {
        final Apps.App app = mPopupApp;
        final Apps.Item item = mPopupItem;
        closePopup();
        if (what == R.string.add) {
            if (!mApps.addToHome(app, Math.round(mPage), mRows)) {
                Toast.makeText(getContext(), R.string.full, Toast.LENGTH_SHORT).show();
                return;
            }
            pageTo(mApps.items.get(mApps.items.size() - 1).page);
            sheetTo(0);
        } else if (what == R.string.remove) {
            mApps.items.remove(item);
            tidy();
        } else if (what == R.string.uninstall) {
            final Intent intent = new Intent(Intent.ACTION_DELETE,
                    Uri.fromParts("package", app.component.getPackageName(), null));
            intent.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            start(intent);
        }
    }

    private void tidy() {
        mApps.compact();
        mApps.save();
        final int last = mApps.pages() - 1;
        if (mPageTo > last || mPage > last) pageTo(last);
        invalidate();
    }

    // ---- mover iconos ----

    private void startDrag() {
        mDragApp = mPopupApp;
        if (mPopupItem != null) mApps.items.remove(mPopupItem);
        closePopup();
        release();
        mMode = DRAG;
        mEdgeSince = 0;
        if (mSheetTo > 0) sheetTo(0);
        mPageTo = Math.round(mPage);
        dragTarget();
    }

    private void dragTarget() {
        mDragPage = Math.round(mPageTo);
        mDragCell = -1;
        final int column = Math.min(Apps.COLUMNS - 1, Math.max(0, (int) ((mX - mGridLeft) / mCellW)));
        if (overRemove()) return;
        if (mY > mDotsY) {
            mDragPage = Apps.DOCK;
            mDragCell = column;
        } else {
            final int row = Math.min(mRows - 1, Math.max(0, (int) ((mY - mGridTop) / mRowH)));
            mDragCell = row * Apps.COLUMNS + column;
        }
    }

    /** Con el icono parado en un borde, pasa de página. */
    private boolean dragEdges(long now) {
        int to = Math.round(mPageTo);
        if (mX < 24 * mDp) to--;
        else if (mX > getWidth() - 24 * mDp) to++;
        if (to == Math.round(mPageTo) || to < 0 || to >= pageCount() || mY > mDotsY) {
            mEdgeSince = 0;
            return false;
        }
        if (mEdgeSince == 0) mEdgeSince = now;
        if (now - mEdgeSince > 600) {
            mEdgeSince = now;
            pageTo(to);
            dragTarget();
        }
        return true;
    }

    private void drop() {
        final Apps.App app = mDragApp;
        dragTarget();
        mDragApp = null;
        if (mDragCell >= 0) {
            final Apps.Item there = mApps.at(mDragPage, mDragCell);
            if (there != null) {
                // Ocupada: el que estaba se aparta al hueco más cercano.
                final int free = nearest(mDragPage, mDragCell);
                if (free >= 0) {
                    there.cell = free;
                } else {
                    mApps.items.remove(there);
                    if (!mApps.addToHome(there.app, 0, mRows)) Toast.makeText(getContext(), R.string.full, Toast.LENGTH_SHORT).show();
                }
            }
            mApps.put(app, mDragPage, mDragCell);
        }
        tidy();
    }

    private int nearest(int page, int cell) {
        final int cells = page == Apps.DOCK ? Apps.COLUMNS : mRows * Apps.COLUMNS;
        int best = -1;
        int bestFar = Integer.MAX_VALUE;
        for (int c = 0; c < cells; c++) {
            if (mApps.at(page, c) != null) continue;
            final int far = Math.abs(c / Apps.COLUMNS - cell / Apps.COLUMNS) + Math.abs(c % Apps.COLUMNS - cell % Apps.COLUMNS);
            if (far < bestFar) {
                best = c;
                bestFar = far;
            }
        }
        return best;
    }
}
