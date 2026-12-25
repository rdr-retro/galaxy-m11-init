package es.raul.asteroid.inicio;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.res.Configuration;
import android.graphics.Insets;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;

/** Pantalla de inicio de ASTEROID para Android 17. */
public class HomeActivity extends Activity {
    private HomeLayout mLayout;
    private HomeView mHome;
    private BroadcastReceiver mPackages;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        mLayout = new HomeLayout(this);
        mHome = mLayout.home();
        setContentView(mLayout);
        getWindow().setDecorFitsSystemWindows(false);
        mLayout.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            @Override
            public WindowInsets onApplyWindowInsets(View v, WindowInsets insets) {
                final Insets bars = insets.getInsets(WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout());
                mLayout.setBars(bars.top, bars.bottom);
                return WindowInsets.CONSUMED;
            }
        });
        mPackages = new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                mHome.reload();
            }
        };
        final IntentFilter filter = new IntentFilter();
        filter.addAction(Intent.ACTION_PACKAGE_ADDED);
        filter.addAction(Intent.ACTION_PACKAGE_REMOVED);
        filter.addAction(Intent.ACTION_PACKAGE_CHANGED);
        filter.addDataScheme("package");
        registerReceiver(mPackages, filter, Context.RECEIVER_EXPORTED);
        styleBars();
    }

    @Override
    protected void onResume() {
        super.onResume();
        mHome.reload();
    }

    @Override
    protected void onPause() {
        super.onPause();
        mHome.cancelTouch();
    }

    // Atrás recoge lo que haya abierto; en el inicio no hace nada.
    @Override
    public void onBackPressed() {
        mHome.goHome();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        mHome.goHome();
    }

    @Override
    public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        mHome.loadColors();
        mLayout.styleSearch();
        styleBars();
    }

    @Override
    protected void onDestroy() {
        unregisterReceiver(mPackages);
        super.onDestroy();
    }

    private void styleBars() {
        final WindowInsetsController bars = getWindow().getInsetsController();
        if (bars == null) return;
        final int light = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
        bars.setSystemBarsAppearance(getResources().getBoolean(R.bool.light_bars) ? light : 0, light);
    }
}
