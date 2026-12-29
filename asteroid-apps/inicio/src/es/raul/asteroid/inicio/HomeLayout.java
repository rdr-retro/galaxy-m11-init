package es.raul.asteroid.inicio;

import android.content.Context;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.TextView;

/** El escritorio dibujado y, encima, el campo de búsqueda del cajón. */
class HomeLayout extends FrameLayout {
    private final HomeView mHome;
    private final View mDockGlass;
    private String mDockTag = "";
    private final EditText mSearch;
    private final float mDp;
    private int mTop;

    HomeLayout(Context context) {
        super(context);
        mDp = getResources().getDisplayMetrics().density;
        mHome = new HomeView(context, this);
        addView(mHome, new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT));
        // Dock de cristal: la app solo marca el elemento y Asteroid lo
        // compone por dentro (Liquid Glass del sistema). Transparente
        // y sin toques: el dedo sigue siendo del escritorio.
        mDockGlass = new View(context);
        mDockGlass.setClickable(false);
        mDockGlass.setFocusable(false);
        mDockGlass.setVisibility(View.GONE);
        addView(mDockGlass, new LayoutParams(0, 0));
        mSearch = new EditText(context);
        mSearch.setBackground(null);
        mSearch.setPadding(0, 0, 0, 0);
        mSearch.setSingleLine(true);
        mSearch.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
        mSearch.setTextSize(17);
        mSearch.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        mSearch.setImeOptions(EditorInfo.IME_ACTION_GO | EditorInfo.IME_FLAG_NO_EXTRACT_UI);
        mSearch.setVisibility(View.GONE);
        mSearch.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {
            }

            @Override
            public void onTextChanged(CharSequence s, int start, int before, int count) {
            }

            @Override
            public void afterTextChanged(Editable s) {
                mHome.setQuery(s.toString());
            }
        });
        mSearch.setOnEditorActionListener(new TextView.OnEditorActionListener() {
            @Override
            public boolean onEditorAction(TextView v, int action, KeyEvent event) {
                mHome.openFirst();
                return true;
            }
        });
        addView(mSearch);
        styleSearch();
        setBars(0, 0);
    }

    HomeView home() {
        return mHome;
    }

    /** Coloca el elemento de cristal sobre la caja del dock. */
    void placeDockGlass(int left, int top, int width, int height) {
        final LayoutParams p = (LayoutParams) mDockGlass.getLayoutParams();
        if (p.width == width && p.height == height
                && p.leftMargin == left && p.topMargin == top) return;
        p.width = width;
        p.height = height;
        p.leftMargin = left;
        p.topMargin = top;
        mDockGlass.setLayoutParams(p);
    }

    /** Marca del dock (huecos de iconos y fundido); solo si cambia. */
    void setDockGlass(String tag, boolean visible) {
        if (!tag.equals(mDockTag)) {
            mDockTag = tag;
            mDockGlass.setTag(tag);
        }
        final int v = visible ? View.VISIBLE : View.GONE;
        if (mDockGlass.getVisibility() != v) mDockGlass.setVisibility(v);
    }

    void styleSearch() {
        mSearch.setTextColor(getContext().getColor(R.color.on_surface));
        mSearch.setContentDescription(getContext().getString(R.string.search));
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldW, int oldH) {
        super.onSizeChanged(w, h, oldW, oldH);
        placeSearch(w);
    }

    void setBars(int top, int bottom) {
        mTop = top;
        placeSearch(getWidth());
        mHome.setBars(top, bottom);
    }

    /** El campo va dentro del buscador que dibuja HomeView. */
    private void placeSearch(int width) {
        final float side = HomeView.searchSide(width, mDp);
        final LayoutParams p = new LayoutParams(LayoutParams.MATCH_PARENT, (int) (52 * mDp));
        p.leftMargin = (int) (side + 52 * mDp);
        p.rightMargin = (int) (side + 16 * mDp);
        p.topMargin = mTop + (int) (HomeView.SEARCH_TOP * mDp);
        mSearch.setLayoutParams(p);
    }

    /** El campo solo existe con el cajón abierto del todo. */
    void showSearch(boolean show) {
        if (show == (mSearch.getVisibility() == View.VISIBLE)) return;
        if (!show) {
            hideKeyboard();
            if (mSearch.getText().length() > 0) mSearch.setText("");
        }
        mSearch.setVisibility(show ? View.VISIBLE : View.GONE);
    }

    boolean searchEmpty() {
        return mSearch.getText().length() == 0;
    }

    void hideKeyboard() {
        keyboard().hideSoftInputFromWindow(getWindowToken(), 0);
        mSearch.clearFocus();
    }

    private InputMethodManager keyboard() {
        return (InputMethodManager) getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
    }

    private boolean onSearch(float x, float y) {
        return mSearch.getVisibility() == View.VISIBLE && x >= mSearch.getLeft() && x < mSearch.getRight()
                && y >= mSearch.getTop() && y < mSearch.getBottom();
    }

    // El campo de búsqueda se queda sus toques; el resto son del escritorio.
    @Override
    public boolean onInterceptTouchEvent(MotionEvent e) {
        return !onSearch(e.getX(), e.getY());
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        mHome.touch(e.getAction(), e.getX(), e.getY());
        return true;
    }
}
