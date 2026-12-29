/*
 * Copyright (C) 2009 The Android Open Source Project
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 * Modificado para ASTEROID (2026): solo API pública de Android 17, aspecto Material
 * (formas, háptica y curvas de movimiento). La lógica es la de Android 2.2.
 */

package es.raul.asteroid.bloqueo;

import android.content.Context;
import android.content.res.Configuration;
import android.content.res.Resources;
import android.content.res.TypedArray;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Rect;
import android.util.AttributeSet;
import android.util.Log;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.animation.AlphaAnimation;
import android.view.animation.Animation;
import android.view.animation.PathInterpolator;
import android.view.animation.TranslateAnimation;
import android.view.animation.Animation.AnimationListener;
import android.widget.ImageView;
import android.widget.TextView;
import android.widget.ImageView.ScaleType;

import java.util.Collections;

/**
 * A special widget containing two Sliders and a threshold for each.  Moving either slider beyond
 * the threshold will cause the registered OnTriggerListener.onTrigger() to be called with
 * whichHandle being {@link OnTriggerListener#LEFT_HANDLE} or {@link OnTriggerListener#RIGHT_HANDLE}
 * Equivalently, selecting a tab will result in a call to
 * {@link OnTriggerListener#onGrabbedStateChange(View, int)} with one of these two states. Releasing
 * the tab will result in whichHandle being {@link OnTriggerListener#NO_HANDLE}.
 *
 */
public class SlidingTab extends ViewGroup {
    private static final String LOG_TAG = "SlidingTab";
    private static final boolean DBG = false;
    private static final int HORIZONTAL = 0; // as defined in attrs.xml
    private static final int VERTICAL = 1;

    // TODO: Make these configurable
    private static final float THRESHOLD = 2.0f / 3.0f;
    private static final int TRACKING_MARGIN = 34; // dp
    private static final int ANIM_DURATION = 250; // Time for most animations (in ms)
    private static final int ANIM_TARGET_TIME = 500; // Time to show targets (in ms)
    private boolean mHoldLeftOnTransition = true;
    private boolean mHoldRightOnTransition = true;

    private OnTriggerListener mOnTriggerListener;
    private int mGrabbedState = OnTriggerListener.NO_HANDLE;
    private boolean mTriggered = false;
    private final float mDensity;

    /**
     * Either {@link #HORIZONTAL} or {@link #VERTICAL}.
     */
    private int mOrientation;

    private boolean mLiquidGlass;
    private boolean mGlassElongatedPill;
    private Slider mLeftSlider;
    private Slider mRightSlider;
    private Slider mCurrentSlider;
    private boolean mTracking;
    private float mThreshold;
    private Slider mOtherSlider;
    private boolean mAnimating;
    private Rect mTmpRect;

    /**
     * Listener used to reset the view when the current animation completes.
     */
    private final AnimationListener mAnimationDoneListener = new AnimationListener() {
        public void onAnimationStart(Animation animation) {

        }

        public void onAnimationRepeat(Animation animation) {

        }

        public void onAnimationEnd(Animation animation) {
            onAnimationDone();
        }
    };

    /**
     * Interface definition for a callback to be invoked when a tab is triggered
     * by moving it beyond a threshold.
     */
    public interface OnTriggerListener {
        /**
         * The interface was triggered because the user let go of the handle without reaching the
         * threshold.
         */
        public static final int NO_HANDLE = 0;

        /**
         * The interface was triggered because the user grabbed the left handle and moved it past
         * the threshold.
         */
        public static final int LEFT_HANDLE = 1;

        /**
         * The interface was triggered because the user grabbed the right handle and moved it past
         * the threshold.
         */
        public static final int RIGHT_HANDLE = 2;

        /**
         * Called when the user moves a handle beyond the threshold.
         *
         * @param v The view that was triggered.
         * @param whichHandle  Which "dial handle" the user grabbed,
         *        either {@link #LEFT_HANDLE}, {@link #RIGHT_HANDLE}.
         */
        void onTrigger(View v, int whichHandle);

        /**
         * Called when the "grabbed state" changes (i.e. when the user either grabs or releases
         * one of the handles.)
         *
         * @param v the view that was triggered
         * @param grabbedState the new state: {@link #NO_HANDLE}, {@link #LEFT_HANDLE},
         * or {@link #RIGHT_HANDLE}.
         */
        void onGrabbedStateChange(View v, int grabbedState);
    }

    /**
     * Simple container class for all things pertinent to a slider.
     * A slider consists of 3 Views:
     *
     * {@link #tab} is the tab shown on the screen in the default state.
     * {@link #text} is the view revealed as the user slides the tab out.
     * {@link #target} is the target the user must drag the slider past to trigger the slider.
     *
     */
    private static class Slider {
        /**
         * Tab alignment - determines which side the tab should be drawn on
         */
        public static final int ALIGN_LEFT = 0;
        public static final int ALIGN_RIGHT = 1;
        public static final int ALIGN_TOP = 2;
        public static final int ALIGN_BOTTOM = 3;
        public static final int ALIGN_UNKNOWN = 4;

        /**
         * States for the view.
         */
        private static final int STATE_NORMAL = 0;
        private static final int STATE_PRESSED = 1;
        private static final int STATE_ACTIVE = 2;

        private final ImageView tab;
        private final TextView text;
        private final ImageView target;
        private boolean removed;
        private int handleWidth;
        private final int handleHeight;
        private final int targetSize;
        private int currentState = STATE_NORMAL;
        private int alignment = ALIGN_UNKNOWN;
        private int alignment_value;

        /**
         * Constructor
         *
         * @param parent the container view of this one
         * @param tabId drawable for the tab
         * @param barId drawable for the bar
         * @param targetId drawable for the target
         */
        Slider(ViewGroup parent, int tabId, int barId, int targetId) {
            final Resources res = parent.getResources();
            handleWidth = res.getDimensionPixelSize(R.dimen.tab_width);
            handleHeight = res.getDimensionPixelSize(R.dimen.tab_height);
            targetSize = res.getDimensionPixelSize(R.dimen.tab_target);

            // Create tab
            tab = new ImageView(parent.getContext());
            setTabBackgroundResource(tabId);
            tab.setScaleType(ScaleType.CENTER);
            tab.setLayoutParams(new LayoutParams(LayoutParams.WRAP_CONTENT,
                    LayoutParams.WRAP_CONTENT));

            // Create hint TextView
            text = new TextView(parent.getContext());
            text.setLayoutParams(new LayoutParams(LayoutParams.WRAP_CONTENT,
                    LayoutParams.MATCH_PARENT));
            setBarBackgroundResource(barId);
            text.setTextAppearance(R.style.TextAppearance_SlidingTabNormal);
            // hint.setSingleLine();  // Hmm.. this causes the text to disappear off-screen

            // Create target
            target = new ImageView(parent.getContext());
            setTarget(targetId);
            target.setScaleType(ScaleType.CENTER);
            target.setLayoutParams(
                    new LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT));
            target.setVisibility(View.INVISIBLE);

            parent.addView(target); // this needs to be first - relies on painter's algorithm
            parent.addView(tab);
            parent.addView(text);
        }

        void setIcon(int iconId) {
            tab.setImageResource(iconId);
        }

        void setTabBackgroundResource(int tabId) {
            // Con Liquid Glass el fondo lo pone el sistema: la
            // pestaña va transparente y el cristal refracta el
            // fondo de pantalla, no un color sólido.
            if (glass) {
                // setBackground(null), no transparente: en Asteroid
                // el color transparente no retira la placa sólida
                // anterior y el cristal la muestreaba (interior
                // plano de otro color, corrección de Raúl).
                tab.setBackground(null);
            } else {
                tab.setBackgroundResource(tabId);
            }
        }

        boolean glass;
        boolean glassElongatedPill;

        void setBarBackgroundResource(int barId) {
            // Con cristal, sin barra blanca tras el tirador: la lente
            // la muestreaba y salian picos oscuros de las letras al
            // deslizar (fotos de Raul en el M11, v98). El texto va
            // sobre el fondo de pantalla, blanco con sombra.
            if (glass) {
                text.setBackground(null);
            } else {
                text.setBackgroundResource(barId);
            }
        }

        void setHintText(int resId) {
            text.setText(resId);
        }

        void hide() {
            if (removed) return;
            boolean horiz = alignment == ALIGN_LEFT || alignment == ALIGN_RIGHT;
            int dx = horiz ? (alignment == ALIGN_LEFT ? alignment_value - tab.getRight()
                    : alignment_value - tab.getLeft()) : 0;
            int dy = horiz ? 0 : (alignment == ALIGN_TOP ? alignment_value - tab.getBottom()
                    : alignment_value - tab.getTop());

            Animation trans = new TranslateAnimation(0, dx, 0, dy);
            trans.setDuration(ANIM_DURATION);
            trans.setFillAfter(true);
            tab.startAnimation(trans);
            text.startAnimation(trans);
            target.setVisibility(View.INVISIBLE);
        }

        void show(boolean animate) {
            if (removed) return;
            text.setVisibility(View.VISIBLE);
            tab.setVisibility(View.VISIBLE);
            //target.setVisibility(View.INVISIBLE);
            if (animate) {
                boolean horiz = alignment == ALIGN_LEFT || alignment == ALIGN_RIGHT;
                int dx = horiz ? (alignment == ALIGN_LEFT ? tab.getWidth() : -tab.getWidth()) : 0;
                int dy = horiz ? 0: (alignment == ALIGN_TOP ? tab.getHeight() : -tab.getHeight());

                Animation trans = new TranslateAnimation(-dx, 0, -dy, 0);
                trans.setDuration(ANIM_DURATION);
                tab.startAnimation(trans);
                text.startAnimation(trans);
            }
        }

        void setState(int state) {
            // Pildora alargada de bloqueo: sin estado pressed en
            // tab ni texto. En Asteroid el velo de pulsado se
            // pinta sobre los bounds sin fondo y salian las
            // «skins» grises al deslizar (rectangulo de la barra
            // de texto entrando en pantalla y pildora grisacea
            // bajo el cristal, correccion de Raul 2026-12-28).
            // El cristal ya muestra el agarre; el resto
            // conserva su pressed de siempre. La llamada usa
            // la misma pildora alargada (orden de Raul
            // 2026-12-29), asi que tampoco lleva skins.
            final boolean pressed = state == STATE_PRESSED && !glassElongatedPill;
            text.setPressed(pressed);
            tab.setPressed(pressed);
            text.setActivated(state == STATE_ACTIVE);
            tab.setActivated(state == STATE_ACTIVE);
            text.setTextAppearance(state == STATE_ACTIVE ? R.style.TextAppearance_SlidingTabActive
                    : R.style.TextAppearance_SlidingTabNormal);
            if (glass) {
                // Sobre el fondo de pantalla, sin barra blanca.
                // Pildora alargada: sin sombra tampoco al
                // agarrar (orden de Raul 2026-12-28).
                text.setTextColor(0xFFFFFFFF);
                if (glassElongatedPill) {
                    text.setShadowLayer(0, 0, 0, 0);
                } else {
                    text.setShadowLayer(6, 0, 2, 0x99000000);
                }
            }
            currentState = state;
        }

        void showTarget() {
            // Con la pildora alargada de cristal sobra la punta:
            // el ovalo blanco con la flecha del target clasico
            // (correccion de Raul 2026-12-28: «Y la punta»). Queda
            // la pildora, icono y texto; el gesto y el umbral no
            // cambian. La llamada, con el mismo estilo desde
            // 2026-12-29, tampoco muestra la punta.
            if (glassElongatedPill) {
                target.setVisibility(View.INVISIBLE);
                return;
            }
            AlphaAnimation alphaAnim = new AlphaAnimation(0.0f, 1.0f);
            alphaAnim.setDuration(ANIM_TARGET_TIME);
            target.startAnimation(alphaAnim);
            target.setVisibility(View.VISIBLE);
        }

        void reset(boolean animate) {
            setState(STATE_NORMAL);
            if (removed) return;
            text.setVisibility(View.VISIBLE);
            text.setTextAppearance(R.style.TextAppearance_SlidingTabNormal);
            if (glass) {
                text.setTextColor(0xFFFFFFFF);
                if (glassElongatedPill) {
                    text.setShadowLayer(0, 0, 0, 0);
                } else {
                    text.setShadowLayer(6, 0, 2, 0x99000000);
                }
            }
            tab.setVisibility(View.VISIBLE);
            target.setVisibility(View.INVISIBLE);
            final boolean horiz = alignment == ALIGN_LEFT || alignment == ALIGN_RIGHT;
            int dx = horiz ? (alignment == ALIGN_LEFT ?  alignment_value - tab.getLeft()
                    : alignment_value - tab.getRight()) : 0;
            int dy = horiz ? 0 : (alignment == ALIGN_TOP ? alignment_value - tab.getTop()
                    : alignment_value - tab.getBottom());
            if (animate) {
                TranslateAnimation trans = new TranslateAnimation(0, dx, 0, dy);
                trans.setDuration(ANIM_DURATION);
                trans.setFillAfter(false);
                text.startAnimation(trans);
                tab.startAnimation(trans);
            } else {
                if (horiz) {
                    text.offsetLeftAndRight(dx);
                    tab.offsetLeftAndRight(dx);
                } else {
                    text.offsetTopAndBottom(dy);
                    tab.offsetTopAndBottom(dy);
                }
                text.clearAnimation();
                tab.clearAnimation();
                target.clearAnimation();
            }
        }

        void setTarget(int targetId) {
            target.setImageResource(targetId);
        }

        /**
         * Layout the given widgets within the parent.
         *
         * @param l the parent's left border
         * @param t the parent's top border
         * @param r the parent's right border
         * @param b the parent's bottom border
         * @param alignment which side to align the widget to
         */
        void layout(int l, int t, int r, int b, int alignment) {
            this.alignment = alignment;
            final int targetWidth = targetSize;
            final int targetHeight = targetSize;
            final int parentWidth = r - l;
            final int parentHeight = b - t;
            // TextView centra con su medida, no con el hueco que le da layout().
            text.measure(View.MeasureSpec.makeMeasureSpec(parentWidth, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(handleHeight, View.MeasureSpec.EXACTLY));

            final int leftTarget = (int) (THRESHOLD * parentWidth) - targetWidth + handleWidth / 2;
            final int rightTarget = (int) ((1.0f - THRESHOLD) * parentWidth) - handleWidth / 2;
            final int left = (parentWidth - handleWidth) / 2;
            final int right = left + handleWidth;

            if (alignment == ALIGN_LEFT || alignment == ALIGN_RIGHT) {
                // horizontal
                final int targetTop = (parentHeight - targetHeight) / 2;
                final int targetBottom = targetTop + targetHeight;
                final int top = (parentHeight - handleHeight) / 2;
                final int bottom = (parentHeight + handleHeight) / 2;
                // Pildoras de bloqueo mas alejadas en reposo
                // (correcciones de Raul 2026-12-28: «estan
                // demasiado cerca en modo estatico alejalos mas»
                // y despues «Mas separados»): quedan 104dp
                // visibles por lado con el icono dentro, y el
                // hueco central es 152dp en pantalla de 360dp.
                // Alargadas hasta el texto (orden de Raul
                // 2026-12-29: «la pildora es muy corta por
                // detras hay un texto que pone desbloquear
                // alargarlo los dos hasta el texto»): la
                // pildora crece 190dp hacia atras, fuera de
                // pantalla en reposo (sale 246dp por su borde),
                // y el texto se ancla a 16dp fuera (oculto en
                // reposo, entra entero antes del umbral), asi
                // que al deslizar queda dentro del cristal, no
                // detras fuera.
                // La punta visible y el hueco no cambian.
                final float density = tab.getResources()
                        .getDisplayMetrics().density;
                final int restOut = glassElongatedPill
                        ? (int) (246 * density) : 0;
                final int textOut = glassElongatedPill
                        ? (int) (16 * density) : 0;
                if (alignment == ALIGN_LEFT) {
                    tab.layout(-restOut, top, handleWidth - restOut, bottom);
                    text.layout(-textOut - parentWidth, top, -textOut, bottom);
                    text.setGravity(Gravity.RIGHT | Gravity.CENTER_VERTICAL);
                    target.layout(leftTarget, targetTop, leftTarget + targetWidth, targetBottom);
                    alignment_value = l - restOut;
                } else {
                    tab.layout(parentWidth - handleWidth + restOut, top,
                            parentWidth + restOut, bottom);
                    text.layout(parentWidth + textOut, top,
                            parentWidth + textOut + parentWidth, bottom);
                    target.layout(rightTarget, targetTop, rightTarget + targetWidth, targetBottom);
                    text.setGravity(Gravity.LEFT | Gravity.CENTER_VERTICAL);
                    alignment_value = r + restOut;
                }
            } else {
                // vertical
                final int targetLeft = (parentWidth - targetWidth) / 2;
                final int targetRight = (parentWidth + targetWidth) / 2;
                final int top = (int) (THRESHOLD * parentHeight) + handleHeight / 2 - targetHeight;
                final int bottom = (int) ((1.0f - THRESHOLD) * parentHeight) - handleHeight / 2;
                if (alignment == ALIGN_TOP) {
                    tab.layout(left, 0, right, handleHeight);
                    text.layout(left, 0 - parentHeight, right, 0);
                    target.layout(targetLeft, top, targetRight, top + targetHeight);
                    alignment_value = t;
                } else {
                    tab.layout(left, parentHeight - handleHeight, right, parentHeight);
                    text.layout(left, parentHeight, right, parentHeight + parentHeight);
                    target.layout(targetLeft, bottom, targetRight, bottom + targetHeight);
                    alignment_value = b;
                }
            }
        }

        public void updateDrawableStates() {
            setState(currentState);
        }

        /**
         * Ensure all the dependent widgets are measured.
         */
        public void measure() {
            tab.measure(View.MeasureSpec.makeMeasureSpec(handleWidth, View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(handleHeight, View.MeasureSpec.EXACTLY));
            text.measure(View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
                    View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED));
        }

        /**
         * Get the measured tab width. Must be called after {@link Slider#measure()}.
         * @return
         */
        public int getTabWidth() {
            return tab.getMeasuredWidth();
        }

        /**
         * Get the measured tab width. Must be called after {@link Slider#measure()}.
         * @return
         */
        public int getTabHeight() {
            return tab.getMeasuredHeight();
        }

        /**
         * Start animating the slider. Note we need two animations since an Animator
         * keeps internal state of the invalidation region which is just the view being animated.
         *
         * @param anim1
         * @param anim2
         */
        public void startAnimation(Animation anim1, Animation anim2) {
            tab.startAnimation(anim1);
            text.startAnimation(anim2);
        }

        public void hideTarget() {
            target.clearAnimation();
            target.setVisibility(View.INVISIBLE);
        }
    }

    public SlidingTab(Context context) {
        this(context, null);
    }

    /**
     * Constructor used when this widget is created from a layout file.
     */
    public SlidingTab(Context context, AttributeSet attrs) {
        super(context, attrs);

        // Allocate a temporary once that can be used everywhere.
        mTmpRect = new Rect();

        TypedArray a = context.obtainStyledAttributes(attrs, new int[] { android.R.attr.orientation });
        mOrientation = a.getInt(0, HORIZONTAL);
        a.recycle();

        mDensity = getResources().getDisplayMetrics().density;
        if (DBG) log("- Density: " + mDensity);

        mLeftSlider = new Slider(this,
                R.drawable.jog_tab_left_unlock,
                R.drawable.jog_tab_bar_left_unlock,
                R.drawable.jog_tab_target_sound);
        mRightSlider = new Slider(this,
                R.drawable.jog_tab_right_sound_off,
                R.drawable.jog_tab_bar_right_sound_off,
                R.drawable.jog_tab_target_sound);

        // setBackgroundColor(0x80808080);
    }

    @Override
    protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int widthSpecMode = MeasureSpec.getMode(widthMeasureSpec);
        int widthSpecSize =  MeasureSpec.getSize(widthMeasureSpec);

        int heightSpecMode = MeasureSpec.getMode(heightMeasureSpec);
        int heightSpecSize =  MeasureSpec.getSize(heightMeasureSpec);

        if (widthSpecMode == MeasureSpec.UNSPECIFIED || heightSpecMode == MeasureSpec.UNSPECIFIED) {
            Log.e("SlidingTab", "SlidingTab cannot have UNSPECIFIED MeasureSpec"
                    +"(wspec=" + widthSpecMode + ", hspec=" + heightSpecMode + ")",
                    new RuntimeException(LOG_TAG + "stack:"));
        }

        mLeftSlider.measure();
        mRightSlider.measure();
        final int leftTabWidth = mLeftSlider.getTabWidth();
        final int rightTabWidth = mRightSlider.getTabWidth();
        final int leftTabHeight = mLeftSlider.getTabHeight();
        final int rightTabHeight = mRightSlider.getTabHeight();
        final int width;
        final int height;
        if (isHorizontal()) {
            // Pildora alargada hasta el texto (350dp cada una):
            // la suma supera la pantalla y la vista no debe
            // medir mas que su padre; las pildoras salen por
            // los bordes en reposo, como ya hacian.
            width = mGlassElongatedPill ? widthSpecSize
                    : Math.max(widthSpecSize, leftTabWidth + rightTabWidth);
            height = Math.max(leftTabHeight, rightTabHeight);
        } else {
            width = Math.max(leftTabWidth, rightTabHeight);
            height = Math.max(heightSpecSize, leftTabHeight + rightTabHeight);
        }
        setMeasuredDimension(width, height);
    }

    @Override
    public boolean onInterceptTouchEvent(MotionEvent event) {
        final int action = event.getAction();
        final float x = event.getX();
        final float y = event.getY();

        if (mAnimating) {
            return false;
        }

        View leftHandle = mLeftSlider.tab;
        leftHandle.getHitRect(mTmpRect);
        boolean leftHit = !mLeftSlider.removed && mTmpRect.contains((int) x, (int) y);

        View rightHandle = mRightSlider.tab;
        rightHandle.getHitRect(mTmpRect);
        boolean rightHit = mTmpRect.contains((int)x, (int) y);

        if (!mTracking && !(leftHit || rightHit)) {
            return false;
        }

        switch (action) {
            case MotionEvent.ACTION_DOWN: {
                mTracking = true;
                mTriggered = false;
                performHapticFeedback(HapticFeedbackConstants.GESTURE_START);
                if (leftHit) {
                    mCurrentSlider = mLeftSlider;
                    mOtherSlider = mRightSlider;
                    mThreshold = isHorizontal() ? THRESHOLD : 1.0f - THRESHOLD;
                    setGrabbedState(OnTriggerListener.LEFT_HANDLE);
                } else {
                    mCurrentSlider = mRightSlider;
                    mOtherSlider = mLeftSlider;
                    mThreshold = isHorizontal() ? 1.0f - THRESHOLD : THRESHOLD;
                    setGrabbedState(OnTriggerListener.RIGHT_HANDLE);
                }
                mCurrentSlider.setState(Slider.STATE_PRESSED);
                mCurrentSlider.showTarget();
                mOtherSlider.hide();
                break;
            }
        }

        return true;
    }

    /**
     * Reset the tabs to their original state and stop any existing animation.
     * Animate them back into place if animate is true.
     *
     * @param animate
     */
    public void reset(boolean animate) {
        mLeftSlider.reset(animate);
        mRightSlider.reset(animate);
        if (!animate) {
            mAnimating = false;
        }
    }

    /** Deja solo la pestaña derecha. */
    void removeLeftTab() {
        reset(false);
        mLeftSlider.removed = true;
        mLeftSlider.tab.setVisibility(View.INVISIBLE);
        mLeftSlider.text.setVisibility(View.INVISIBLE);
        mLeftSlider.target.setVisibility(View.INVISIBLE);
    }

    @Override
    public void setVisibility(int visibility) {
        // Clear animations so sliders don't continue to animate when we show the widget again.
        if (visibility != getVisibility() && visibility == View.INVISIBLE) {
           reset(false);
        }
        super.setVisibility(visibility);
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (mTracking) {
            final int action = event.getAction();
            final float x = event.getX();
            final float y = event.getY();

            switch (action) {
                case MotionEvent.ACTION_MOVE:
                    if (withinView(x, y, this) ) {
                        moveHandle(x, y);
                        float position = isHorizontal() ? x : y;
                        float target = mThreshold * (isHorizontal() ? getWidth() : getHeight());
                        boolean thresholdReached;
                        if (isHorizontal()) {
                            thresholdReached = mCurrentSlider == mLeftSlider ?
                                    position > target : position < target;
                        } else {
                            thresholdReached = mCurrentSlider == mLeftSlider ?
                                    position < target : position > target;
                        }
                        if (!mTriggered && thresholdReached) {
                            mTriggered = true;
                            mTracking = false;
                            mCurrentSlider.setState(Slider.STATE_ACTIVE);
                            boolean isLeft = mCurrentSlider == mLeftSlider;
                            dispatchTriggerEvent(isLeft ?
                                OnTriggerListener.LEFT_HANDLE : OnTriggerListener.RIGHT_HANDLE);

                            startAnimating(isLeft ? mHoldLeftOnTransition : mHoldRightOnTransition);
                            setGrabbedState(OnTriggerListener.NO_HANDLE);
                        }
                        break;
                    }
                    // Intentionally fall through - we're outside tracking rectangle

                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_CANCEL:
                    mTracking = false;
                    mTriggered = false;
                    mOtherSlider.show(true);
                    mCurrentSlider.reset(false);
                    mCurrentSlider.hideTarget();
                    mCurrentSlider = null;
                    mOtherSlider = null;
                    setGrabbedState(OnTriggerListener.NO_HANDLE);
                    break;
            }
        }

        return mTracking || super.onTouchEvent(event);
    }

    void startAnimating(final boolean holdAfter) {
        mAnimating = true;
        final Animation trans1;
        final Animation trans2;
        final Slider slider = mCurrentSlider;
        final Slider other = mOtherSlider;
        final int dx;
        final int dy;
        if (isHorizontal()) {
            int right = slider.tab.getRight();
            int width = slider.tab.getWidth();
            int left = slider.tab.getLeft();
            int viewWidth = getWidth();
            int holdOffset = holdAfter ? 0 : width; // how much of tab to show at the end of anim
            dx =  slider == mRightSlider ? - (right + viewWidth - holdOffset)
                    : (viewWidth - left) + viewWidth - holdOffset;
            dy = 0;
        } else {
            int top = slider.tab.getTop();
            int bottom = slider.tab.getBottom();
            int height = slider.tab.getHeight();
            int viewHeight = getHeight();
            int holdOffset = holdAfter ? 0 : height; // how much of tab to show at end of anim
            dx = 0;
            dy =  slider == mRightSlider ? (top + viewHeight - holdOffset)
                    : - ((viewHeight - bottom) + viewHeight - holdOffset);
        }
        trans1 = new TranslateAnimation(0, dx, 0, dy);
        trans1.setDuration(ANIM_DURATION);
        trans1.setInterpolator(new PathInterpolator(0.3f, 0f, 0.8f, 0.15f));
        trans1.setFillAfter(true);
        trans2 = new TranslateAnimation(0, dx, 0, dy);
        trans2.setDuration(ANIM_DURATION);
        trans2.setInterpolator(new PathInterpolator(0.3f, 0f, 0.8f, 0.15f));
        trans2.setFillAfter(true);

        trans1.setAnimationListener(new AnimationListener() {
            public void onAnimationEnd(Animation animation) {
                Animation anim;
                if (holdAfter) {
                    anim = new TranslateAnimation(dx, dx, dy, dy);
                    anim.setDuration(1000); // plenty of time for transitions
                    mAnimating = false;
                } else {
                    anim = new AlphaAnimation(0.5f, 1.0f);
                    anim.setDuration(ANIM_DURATION);
                    resetView();
                }
                anim.setAnimationListener(mAnimationDoneListener);

                /* Animation can be the same for these since the animation just holds */
                mLeftSlider.startAnimation(anim, anim);
                mRightSlider.startAnimation(anim, anim);
            }

            public void onAnimationRepeat(Animation animation) {

            }

            public void onAnimationStart(Animation animation) {

            }

        });

        slider.hideTarget();
        slider.startAnimation(trans1, trans2);
    }

    private void onAnimationDone() {
        resetView();
        mAnimating = false;
    }

    private boolean withinView(final float x, final float y, final View view) {
        final float margin = TRACKING_MARGIN * mDensity;
        return isHorizontal() && y > -margin && y < margin + view.getHeight()
            || !isHorizontal() && x > -margin && x < margin + view.getWidth();
    }

    private boolean isHorizontal() {
        return mOrientation == HORIZONTAL;
    }

    private void resetView() {
        mLeftSlider.reset(false);
        mRightSlider.reset(false);
        // onLayout(true, getLeft(), getTop(), getLeft() + getWidth(), getTop() + getHeight());
    }

    @Override
    protected void onLayout(boolean changed, int l, int t, int r, int b) {
        if (!changed) return;

        // Center the widgets in the view
        mLeftSlider.layout(l, t, r, b, isHorizontal() ? Slider.ALIGN_LEFT : Slider.ALIGN_BOTTOM);
        mRightSlider.layout(l, t, r, b, isHorizontal() ? Slider.ALIGN_RIGHT : Slider.ALIGN_TOP);
        // Las pestañas nacen en el borde: ahí no manda el gesto de Atrás.
        setSystemGestureExclusionRects(Collections.singletonList(new Rect(0, 0, r - l, b - t)));
    }

    private void moveHandle(float x, float y) {
        final View handle = mCurrentSlider.tab;
        final View content = mCurrentSlider.text;
        if (isHorizontal()) {
            // Pildora alargada hasta el texto: el ancla del
            // arrastre es el icono (a 46dp de la punta), no el
            // centro de la pildora; con el centro, al agarrar
            // la punta la pildora saltaria media longitud.
            final int anchor = mGlassElongatedPill
                    ? (int) ((mCurrentSlider == mLeftSlider
                            ? handle.getWidth() - 46 * mDensity
                            : 46 * mDensity))
                    : handle.getWidth() / 2;
            int deltaX = (int) x - handle.getLeft() - anchor;
            handle.offsetLeftAndRight(deltaX);
            content.offsetLeftAndRight(deltaX);
        } else {
            int deltaY = (int) y - handle.getTop() - (handle.getHeight() / 2);
            handle.offsetTopAndBottom(deltaY);
            content.offsetTopAndBottom(deltaY);
        }
        invalidate(); // TODO: be more conservative about what we're invalidating
    }

    /**
     * Tiradores con Liquid Glass del sistema (orden de Raúl
     * 2026-12-28): cada pestaña se marca y Asteroid compone el
     * cristal; la geometría se extiende fuera de pantalla para que
     * el lado pegado al borde sea recto, como la forma de siempre.
     * Sin la feature no se marca nada y van sólidos (Android
     * normal). Lo piden la pantalla de bloqueo y la de llamada
     * (orden de Raúl 2026-12-28).
     */
    public void setLiquidGlass(boolean on) {
        setLiquidGlass(on, false);
    }

    /**
     * Como setLiquidGlass, pero solo alargando la pildora del
     * tirador de bloqueo (correccion de Raul 2026-12-28: «dejalo
     * como antes solo alargando la pildora»; la franja completa
     * de lado a lado y la lente grande estaban rotas). La
     * pildora de antes (104x80dp, clean estilo dock) paso a
     * 160x80dp y despues, hasta el texto de detras (orden de
     * Raul 2026-12-29), a 350x80dp creciendo hacia atras:
     * misma altura y estilo, punta visible en reposo igual
     * (104dp, hueco central 152dp) y deslizando sin
     * encogerse, con «Desbloquear» / «Desactivar sonido»
     * dentro del cristal. La llamada usa el mismo estilo
     * desde 2026-12-29 (orden de Raul: «vas a poner el mismo
     * estilo de tiradores a la pantalla de llamada»).
     */
    public void setLiquidGlass(boolean on, boolean elongatedPill) {
        mGlassElongatedPill = elongatedPill;
        mLiquidGlass = on && getContext().getPackageManager()
                .hasSystemFeature("es.raul.asteroid.liquid_glass");
        if (!mLiquidGlass) return;
        mLeftSlider.glass = true;
        mRightSlider.glass = true;
        mLeftSlider.glassElongatedPill = elongatedPill;
        mRightSlider.glassElongatedPill = elongatedPill;
        if (elongatedPill) {
            // Solo alargar la pildora: 104 -> 160 -> 350dp de
            // ancho (190dp mas hacia atras, hasta cubrir el
            // texto mas largo, «Desactivar sonido» 176dp medidos),
            // misma altura (80dp).
            final int pillWidth = (int) (350 * mDensity);
            mLeftSlider.handleWidth = pillWidth;
            mRightSlider.handleWidth = pillWidth;
            // Icono en la punta, un poco mas atras (correcciones
            // de Raul 2026-12-28: «ajusta los iconos justo en la
            // punta» y despues «los iconos un poco mas atras»).
            // Con 68dp de padding hacia la punta, el centro del
            // icono queda a 46dp del extremo interior (antes
            // 40dp, el centro de la semicircunferencia): 6dp mas
            // atras, simetrico y moviendose con la pildora. El
            // icono va por encima del Liquid Glass: la marca
            // lleva fg (updateGlassTags) y el sistema lo
            // redibuja tras componer el cristal, sin refraccion,
            // lupa, RGB ni tinte.
            // Padding hacia la punta: el contenido visible
            // sigue siendo 92dp junto a la punta (centro del
            // icono a 46dp), el resto es pildora hacia atras.
            final int tipPad = (int) ((350 - 92) * mDensity);
            mLeftSlider.tab.setPadding(tipPad, 0, 0, 0);
            mRightSlider.tab.setPadding(0, 0, tipPad, 0);
            mLeftSlider.hideTarget();
            mRightSlider.hideTarget();
            requestLayout();
        }
        mLeftSlider.tab.setBackground(null);
        mRightSlider.tab.setBackground(null);
        // Cristal limpio como el dock aprobado (corrección de Raúl
        // 2026-12-28: «Se ve horrible»): sin tinte oscuro/azul, que
        // dejaba el interior gris plano, y clean=1, sin banda gruesa
        // ni filo despegado, y centro uniforme sin zona de otro
        // color: mismo cristal en centro y borde, como el dock.
        for (Slider slider : new Slider[] {mLeftSlider, mRightSlider}) {
            slider.text.setBackground(null);
            slider.text.setTextColor(0xFFFFFFFF);
            // Sin sombra ni gaussiano en la pildora de bloqueo
            // (orden de Raul 2026-12-28: «que no tenga sombra con
            // gusiano nada»): ni sombra del texto; la llamada,
            // con el mismo estilo, tampoco la lleva.
            if (mGlassElongatedPill) {
                slider.text.setShadowLayer(0, 0, 0, 0);
                // Texto por encima del cristal con gaussiano:
                // el sistema lo retira de la primera pasada y
                // lo redibuja tras componer, nitido.
                slider.text.setTag("asteroid:liquid-glass-fg");
            } else {
                slider.text.setShadowLayer(3 * mDensity, 0, mDensity, 0x99000000);
            }
        }
        updateGlassTags();
    }

    /**
     * Geometria del cristal segun lo pegado que este el tirador al
     * borde: pegado, lado recto (extension fuera de pantalla);
     * despegado al deslizar, forma completa redondeada por los dos
     * lados. Con la extension fija de 40dp el cristal se estiraba
     * sobre la barra y no adoptaba la forma completa (fotos de
     * Raul en el M11, v98).
     */
    private void updateGlassTags() {
        if (!mLiquidGlass) return;
        setTag(null);
        // Sin solaparse (corrección de Raúl 2026-12-28): hide()
        // solo anima la otra pestaña y el compositor de cristal
        // marca por bounds, ignorando la animación, así que las
        // dos píldoras alargadas se solapaban con doble borde al
        // deslizar. La otra píldora se funde según la distancia
        // entre ambas y llega a alpha 0 antes de tocarse: nunca
        // hay cristal sobre cristal. Solo píldora alargada de
        // bloqueo y llamada, mismo estilo.
        float leftAlpha = 1.0f;
        float rightAlpha = 1.0f;
        if (mGlassElongatedPill && (mTracking || mAnimating)
                && mCurrentSlider != null) {
            final float gapDp = (mRightSlider.tab.getLeft()
                    - mLeftSlider.tab.getRight()) / mDensity;
            final float fade = Math.max(0.0f, Math.min(1.0f, gapDp / 56.0f));
            if (mCurrentSlider == mLeftSlider) {
                rightAlpha = fade;
            } else {
                leftAlpha = fade;
            }
        }
        mLeftSlider.tab.setAlpha(leftAlpha);
        mRightSlider.tab.setAlpha(rightAlpha);
        // Pildora alargada hasta el texto: la geometria del
        // cristal no sale mas de 96dp por el borde (la de
        // reposo aprobada con la pildora de 160dp). Con los
        // 350dp enteros fuera de pantalla, el centro de la
        // lente quedaba fuera y el muestreo del fondo se
        // pegaba a la columna del borde: franjas oscuras en
        // reposo. Al deslizar, la geometria crece con la
        // pildora y cubre el texto dentro del cristal.
        final float viewWidthDp = getWidth() / mDensity;
        final float leftTabLeftDp = mLeftSlider.tab.getLeft() / mDensity;
        final float leftTabRightDp = mLeftSlider.tab.getRight() / mDensity;
        final float leftTabWidthDp = mLeftSlider.tab.getWidth() / mDensity;
        final float rightTabLeftDp = mRightSlider.tab.getLeft() / mDensity;
        final float rightTabRightDp = mRightSlider.tab.getRight() / mDensity;
        final float rightTabWidthDp = mRightSlider.tab.getWidth() / mDensity;
        final float leftGeomLeftDp = Math.max(leftTabLeftDp - 40, -96);
        final float leftOx = mGlassElongatedPill
                ? leftGeomLeftDp - leftTabLeftDp
                : -Math.max(0, Math.min(40, 40 - leftTabLeftDp));
        final float leftOw = mGlassElongatedPill
                ? (leftTabRightDp - leftGeomLeftDp) - leftTabWidthDp
                : Math.max(0, Math.min(40, 40 - leftTabLeftDp));
        final float rightGeomRightDp = Math.min(rightTabRightDp + 40,
                viewWidthDp + 96);
        final float rightDist = getWidth() > 0
                ? viewWidthDp - rightTabRightDp : 0;
        final float rightOw = mGlassElongatedPill
                ? (rightGeomRightDp - rightTabLeftDp) - rightTabWidthDp
                : Math.max(0, Math.min(40, 40 - rightDist));
        // Icono por encima del cristal (correccion de Raul
        // 2026-12-28: «deben de estar por encima de liquid glass
        // para que no les afecte»): solo pildora alargada de
        // bloqueo, fg con el disco del icono (centro a 46dp de
        // la punta: 304dp en la izquierda de 350dp, 46dp en la
        // derecha; radio 22dp) y el sistema lo redibuja despues
        // de componer el cristal, nitido y sin disco. La
        // llamada lo lleva igual, mismo estilo.
        // Variante con desenfoque gaussiano ligero blur=3dp en
        // los tiradores de bloqueo (orden de Raul 2026-12-29),
        // como el boton con blur aprobado. Solo pildora
        // alargada, bloqueo y llamada. Icono fg y texto
        // (marca liquid-glass-fg) van por encima, nitidos y
        // sin sombra, sin que el gaussiano les afecte.
        final String leftFg = mGlassElongatedPill ? ";fg=304,40,22;noshade=1;blur=3" : "";
        final String rightFg = mGlassElongatedPill ? ";fg=46,40,22;noshade=1;blur=3" : "";
        mLeftSlider.tab.setTag("asteroid:liquid-glass;shape=rounded;radius=40"
                + ";interactive=1;clean=1;alpha=" + leftAlpha
                + ";ox=" + leftOx + ";ow=" + leftOw + leftFg);
        mRightSlider.tab.setTag("asteroid:liquid-glass;shape=rounded;radius=40"
                + ";interactive=1;clean=1;alpha=" + rightAlpha
                + ";ow=" + rightOw + rightFg);
    }

    @Override
    protected void dispatchDraw(android.graphics.Canvas canvas) {
        updateGlassTags();
        super.dispatchDraw(canvas);
    }

    /**
     * Sets the left handle icon to a given resource.
     *
     * The resource should refer to a Drawable object, or use 0 to remove
     * the icon.
     *
     * @param iconId the resource ID of the icon drawable
     * @param targetId the resource of the target drawable
     * @param barId the resource of the bar drawable (stateful)
     * @param tabId the resource of the
     */
    public void setLeftTabResources(int iconId, int targetId, int barId, int tabId) {
        mLeftSlider.setIcon(iconId);
        mLeftSlider.setTarget(targetId);
        mLeftSlider.setBarBackgroundResource(barId);
        mLeftSlider.setTabBackgroundResource(tabId);
        mLeftSlider.updateDrawableStates();
    }

    /**
     * Sets the left handle hint text to a given resource string.
     *
     * @param resId
     */
    public void setLeftHintText(int resId) {
        if (isHorizontal()) {
            mLeftSlider.setHintText(resId);
        }
    }

    /**
     * Sets the right handle icon to a given resource.
     *
     * The resource should refer to a Drawable object, or use 0 to remove
     * the icon.
     *
     * @param iconId the resource ID of the icon drawable
     * @param targetId the resource of the target drawable
     * @param barId the resource of the bar drawable (stateful)
     * @param tabId the resource of the
     */
    public void setRightTabResources(int iconId, int targetId, int barId, int tabId) {
        mRightSlider.setIcon(iconId);
        mRightSlider.setTarget(targetId);
        mRightSlider.setBarBackgroundResource(barId);
        mRightSlider.setTabBackgroundResource(tabId);
        mRightSlider.updateDrawableStates();
    }

    /**
     * Sets the left handle hint text to a given resource string.
     *
     * @param resId
     */
    public void setRightHintText(int resId) {
        if (isHorizontal()) {
            mRightSlider.setHintText(resId);
        }
    }

    public void setHoldAfterTrigger(boolean holdLeft, boolean holdRight) {
        mHoldLeftOnTransition = holdLeft;
        mHoldRightOnTransition = holdRight;
    }

    /**
     * Registers a callback to be invoked when the user triggers an event.
     *
     * @param listener the OnDialTriggerListener to attach to this view
     */
    public void setOnTriggerListener(OnTriggerListener listener) {
        mOnTriggerListener = listener;
    }

    /**
     * Dispatches a trigger event to listener. Ignored if a listener is not set.
     * @param whichHandle the handle that triggered the event.
     */
    private void dispatchTriggerEvent(int whichHandle) {
        performHapticFeedback(HapticFeedbackConstants.CONFIRM);
        if (mOnTriggerListener != null) {
            mOnTriggerListener.onTrigger(this, whichHandle);
        }
    }

    /**
     * Sets the current grabbed state, and dispatches a grabbed state change
     * event to our listener.
     */
    private void setGrabbedState(int newState) {
        if (newState != mGrabbedState) {
            mGrabbedState = newState;
            if (mOnTriggerListener != null) {
                mOnTriggerListener.onGrabbedStateChange(this, mGrabbedState);
            }
        }
    }

    private void log(String msg) {
        Log.d(LOG_TAG, msg);
    }
}
