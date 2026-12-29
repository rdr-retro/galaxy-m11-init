package es.raul.asteroid.liquidglassdemo;

import android.app.Activity;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.RectF;
import android.os.Bundle;
import android.text.Layout;
import android.text.StaticLayout;
import android.text.TextPaint;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.TextView;

/**
 * Demo hecha por Muse. La app NO lleva Liquid Glass dentro: solo lo pide.
 *
 * - En Asteroid, el sistema anuncia la feature
 *   {@code es.raul.asteroid.liquid_glass}; la app marca cada elemento con
 *   {@code setTag("asteroid:liquid-glass;...")} y el compositor del
 *   sistema lo rellena con su material (refracción, lupa, RGB puro).
 *   Solo dos elementos, los pedidos por Raúl: el botón normal y el
 *   mismo botón con desenfoque gaussiano ligero por encima
 *   ({@code blur=2}, sin perder el glass).
 * - En Android normal (Xperia) la feature no existe y la misma app cae a
 *   Material Design: los dos botones en Material, sin cristal.
 */
public class MainActivity extends Activity {
    static final String FEATURE = "es.raul.asteroid.liquid_glass";

    // Geometría en dp (x, y, ancho, alto), compartida por el cristal
    // de Asteroid y el fallback Material. Solo lo pedido: botón normal
    // y el mismo botón con gaussiano ligero.
    static final float[][] BOXES = {
        {22, 114, 150, 46},   // botón normal
        {188, 114, 150, 46},  // mismo botón + blur ligero
    };
    static final String[] TAGS = {
        "asteroid:liquid-glass;interactive=1",
        "asteroid:liquid-glass;interactive=1;blur=2",
    };

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        boolean asteroidGlass = getPackageManager().hasSystemFeature(FEATURE);
        float density = getResources().getDisplayMetrics().density;

        FrameLayout root = new FrameLayout(this);
        root.addView(new DemoView(this, asteroidGlass),
                new FrameLayout.LayoutParams(
                        FrameLayout.LayoutParams.MATCH_PARENT,
                        FrameLayout.LayoutParams.MATCH_PARENT));

        String[] labels = {
            "Botón normal",
            asteroidGlass ? "Mismo botón + blur ligero" : "Mismo botón (Material)",
        };
        float[][] labelPos = {
            {22, 94}, {188, 94},
        };
        for (int i = 0; i < labels.length; i++) {
            TextView label = new TextView(this);
            label.setText(labels[i]);
            label.setTextSize(13);
            label.setTextColor(Color.rgb(60, 60, 60));
            // Sin fondo: el rectángulo casi blanco borraba el Lorem
            // ipsum sobre los botones y se leía como blanco saliéndose
            // del cristal (corrección de Raúl).
            FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(
                    (int) (170 * density), (int) (20 * density));
            lp.leftMargin = (int) (labelPos[i][0] * density);
            lp.topMargin = (int) (labelPos[i][1] * density);
            root.addView(label, lp);
        }

        if (asteroidGlass) {
            // Cada elemento: una View transparente marcada. Asteroid la
            // compone; las etiquetas van como hermanas fuera del cristal
            // (lo de dentro quedaría bajo la lente).
            for (int i = 0; i < BOXES.length; i++) {
                View glass = new View(this);
                glass.setTag(TAGS[i]);
                FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(
                        (int) (BOXES[i][2] * density), (int) (BOXES[i][3] * density));
                lp.leftMargin = (int) (BOXES[i][0] * density);
                lp.topMargin = (int) (BOXES[i][1] * density);
                root.addView(glass, lp);
            }
        }
        setContentView(root);
    }

    static class DemoView extends View {
        private final boolean asteroidGlass;
        private final TextPaint text = new TextPaint(Paint.ANTI_ALIAS_FLAG);
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);

        DemoView(Context context, boolean asteroidGlass) {
            super(context);
            this.asteroidGlass = asteroidGlass;
            text.setColor(Color.rgb(26, 26, 26));
        }

        private RectF box(float density, int i) {
            float[] b = BOXES[i];
            return new RectF(b[0] * density, b[1] * density,
                    (b[0] + b[2]) * density, (b[1] + b[3]) * density);
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float density = getResources().getDisplayMetrics().density;
            canvas.drawColor(Color.rgb(247, 247, 245));
            float margin = 22 * density;

            text.setTextSize(28 * density);
            text.setFakeBoldText(true);
            canvas.drawText("Lorem ipsum", margin, 42 * density, text);
            text.setFakeBoldText(false);
            text.setTextSize(14 * density);
            text.setColor(Color.rgb(85, 85, 85));
            canvas.drawText(asteroidGlass
                    ? "Botón Liquid Glass (lo pone Asteroid)"
                    : "Material Design (sin Liquid Glass en este sistema)",
                    margin, 66 * density, text);
            text.setColor(Color.rgb(26, 26, 26));

            // Mucho Lorem ipsum llenando la pantalla, también bajo el cristal.
            StringBuilder lorem = new StringBuilder();
            String paragraph = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, "
                    + "sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. "
                    + "Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris "
                    + "nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in "
                    + "reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla "
                    + "pariatur. ";
            for (int i = 0; i < 8; i++) {
                lorem.append(paragraph);
            }
            text.setTextSize(16 * density);
            StaticLayout layout = StaticLayout.Builder
                    .obtain(lorem, 0, lorem.length(), text,
                            (int) (getWidth() - margin * 2))
                    .setLineSpacing(0, 1.35f)
                    .build();
            canvas.save();
            canvas.translate(margin, 80 * density);
            layout.draw(canvas);
            canvas.restore();

            if (!asteroidGlass) {
                drawMaterial(canvas, density);
            }

            paint.setStyle(Paint.Style.FILL);
            paint.setColor(Color.rgb(247, 247, 245));
            canvas.drawRect(0, getHeight() - 34 * density, getWidth(), getHeight(), paint);
            text.setTextSize(13 * density);
            text.setColor(Color.rgb(51, 51, 51));
            canvas.drawText("Demo hecha por Muse", margin, getHeight() - 14 * density, text);
        }

        /** Fallback Material Design: los dos botones sin cristal. */
        private void drawMaterial(Canvas canvas, float density) {
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(Color.rgb(103, 80, 164));
            for (int i = 0; i < 2; i++) {
                RectF b = box(density, i);
                paint.setShadowLayer(6 * density, 0, 2 * density, Color.argb(70, 0, 0, 0));
                canvas.drawRoundRect(b, b.height() / 2, b.height() / 2, paint);
                paint.clearShadowLayer();
            }
        }
    }
}
