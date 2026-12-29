package es.raul.asteroid.bloqueo;

import android.app.Activity;
import android.content.res.Configuration;
import android.graphics.Insets;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

/** Pantalla de bloqueo de Android 2.2 como app de Android 17. */
public class LockActivity extends Activity implements KeyguardScreenCallback {

    private KeyguardUpdateMonitor mMonitor;
    private LockScreen mLockScreen;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setShowWhenLocked(true);
        mMonitor = new KeyguardUpdateMonitor(this);
        mLockScreen = new LockScreen(this, getResources().getConfiguration(), mMonitor, this);
        // Sin velo blanquecino con Liquid Glass: el fondo de
        // pantalla se ve perfectisimo y el cristal va encima
        // (fotos de Raul en el M11, v98). Sin la feature, el velo
        // de siempre para legibilidad en Android normal.
        if (!getPackageManager().hasSystemFeature("es.raul.asteroid.liquid_glass")) {
            mLockScreen.setBackgroundColor(getColor(R.color.scrim));
        }
        mLockScreen.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            @Override
            public WindowInsets onApplyWindowInsets(View v, WindowInsets insets) {
                final Insets bars = insets.getInsets(WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout());
                v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
                return WindowInsets.CONSUMED;
            }
        });
        setContentView(mLockScreen);

        final WindowInsetsController bars = getWindow().getInsetsController();
        if (bars != null) {
            final int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                    | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            bars.setSystemBarsAppearance(getResources().getBoolean(R.bool.light_bars) ? light : 0, light);
        }
        // Atrás no desbloquea.
        getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                OnBackInvokedDispatcher.PRIORITY_DEFAULT, new OnBackInvokedCallback() {
            @Override
            public void onBackInvoked() {
            }
        });
    }

    @Override
    protected void onResume() {
        super.onResume();
        mLockScreen.onResume();
    }

    @Override
    protected void onDestroy() {
        mLockScreen.cleanUp();
        mMonitor.stop();
        super.onDestroy();
    }

    @Override
    public void goToUnlockScreen() {
        // Deja ver la pestaña llegando al otro lado antes de irse.
        mLockScreen.postDelayed(new Runnable() {
            @Override
            public void run() {
                finish();
            }
        }, 200);
    }

    @Override
    public void pokeWakelock() {
        // La pantalla la gobierna el sistema; tocarla ya la mantiene encendida.
    }

    @Override
    public void recreateMe(Configuration config) {
        recreate();
    }
}
