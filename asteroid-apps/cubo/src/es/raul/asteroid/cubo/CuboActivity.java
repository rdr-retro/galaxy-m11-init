package es.raul.asteroid.cubo;
import android.app.Activity;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.os.Bundle;
import android.view.View;
/** Cubo 3D girando (Canvas): variante que la VM de Asteroid pinta
    en cualquier arquitectura, incluido el S3 mini armv7. */
public class CuboActivity extends Activity {
    @Override protected void onCreate(Bundle b) { super.onCreate(b); setContentView(new CuboView(this)); }
    static class CuboView extends View {
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        CuboView(Context c) { super(c); }
        @Override protected void onDraw(Canvas cv) {
            cv.drawColor(Color.rgb(10, 18, 36));
            float t = (System.currentTimeMillis() % 6283) / 1000f;
            float cx = getWidth() / 2f, cy = getHeight() / 2f;
            float s = Math.min(getWidth(), getHeight()) * 0.30f;
            double[][] v = new double[8][3];
            int i = 0;
            for (int x = -1; x <= 1; x += 2) for (int y = -1; y <= 1; y += 2) for (int z = -1; z <= 1; z += 2)
                v[i++] = new double[]{x, y, z};
            int[][] e = {{0,1},{0,2},{0,4},{1,3},{1,5},{2,3},{2,6},{3,7},{4,5},{4,6},{5,7},{6,7}};
            float[][] pr = new float[8][2];
            for (i = 0; i < 8; i++) {
                double x = v[i][0], y = v[i][1], z = v[i][2];
                double x1 = x * Math.cos(t) - z * Math.sin(t), z1 = x * Math.sin(t) + z * Math.cos(t);
                double y1 = y * Math.cos(t * 0.7) - z1 * Math.sin(t * 0.7);
                double d = 3.2 + z1 * 0.4;
                pr[i][0] = cx + (float) (x1 * s / d * 2.2);
                pr[i][1] = cy + (float) (y1 * s / d * 2.2);
            }
            p.setStrokeWidth(6f); p.setColor(Color.rgb(64, 255, 140));
            for (int[] a : e) cv.drawLine(pr[a[0]][0], pr[a[0]][1], pr[a[1]][0], pr[a[1]][1], p);
            p.setColor(Color.WHITE); p.setTextSize(42f); p.setTextAlign(Paint.Align.CENTER);
            cv.drawText("Cubo 3D", cx, 80f, p);
            postInvalidateDelayed(33);
        }
    }
}
