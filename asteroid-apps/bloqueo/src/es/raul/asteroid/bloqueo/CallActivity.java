package es.raul.asteroid.bloqueo;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.database.Cursor;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Bundle;
import android.os.SystemClock;
import android.provider.ContactsContract;
import android.telecom.TelecomManager;
import android.telephony.TelephonyManager;
import android.text.TextUtils;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.widget.TextView;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

/** Llamada entrante: la pantalla de bloqueo con las pestañas de coger y colgar. */
public class CallActivity extends Activity implements SlidingTab.OnTriggerListener {

    private View mRoot;
    private TextView mState;
    private SlidingTab mSelector;
    /** Cuándo se descolgó; 0 mientras suena. */
    private long mSince;

    private final BroadcastReceiver mReceiver = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            show(intent.getStringExtra(TelephonyManager.EXTRA_STATE));
        }
    };

    private final Runnable mTick = new Runnable() {
        @Override
        public void run() {
            final long s = (SystemClock.elapsedRealtime() - mSince) / 1000;
            final String time = s / 60 + ":" + (s % 60 < 10 ? "0" : "") + s % 60;
            mState.setText(getString(R.string.call_active, time));
            mRoot.postDelayed(this, 1000);
        }
    };

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setShowWhenLocked(true);
        setTurnScreenOn(true);
        setContentView(R.layout.call_screen);
        mRoot = findViewById(R.id.root);
        mRoot.setBackgroundColor(getColor(R.color.scrim));
        mRoot.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            @Override
            public WindowInsets onApplyWindowInsets(View v, WindowInsets insets) {
                final Insets bars = insets.getInsets(WindowInsets.Type.systemBars()
                        | WindowInsets.Type.displayCutout());
                v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
                return WindowInsets.CONSUMED;
            }
        });
        final WindowInsetsController bars = getWindow().getInsetsController();
        if (bars != null) {
            final int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                    | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            bars.setSystemBarsAppearance(getResources().getBoolean(R.bool.light_bars) ? light : 0, light);
        }
        // Atrás no cuelga.
        getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                OnBackInvokedDispatcher.PRIORITY_DEFAULT, new OnBackInvokedCallback() {
            @Override
            public void onBackInvoked() {
            }
        });

        final TelephonyManager phone = getSystemService(TelephonyManager.class);
        final String operator = phone.getNetworkOperatorName();
        ((TextView) findViewById(R.id.carrier)).setText(operator);
        final String number = getIntent().getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER);
        ((TextView) findViewById(R.id.caller)).setText(
                TextUtils.isEmpty(number) ? getString(R.string.call_unknown) : nameOf(number));
        mState = (TextView) findViewById(R.id.call_state);
        mState.setText(R.string.call_incoming);

        mSelector = (SlidingTab) findViewById(R.id.tab_selector);
        mSelector.setHoldAfterTrigger(true, true);
        mSelector.setLeftHintText(R.string.call_answer);
        mSelector.setLeftTabResources(R.drawable.ic_jog_dial_answer, R.drawable.jog_tab_target_answer,
                R.drawable.jog_tab_bar_left_answer, R.drawable.jog_tab_left_answer);
        mSelector.setRightHintText(R.string.call_hang_up);
        mSelector.setRightTabResources(R.drawable.ic_jog_dial_reject, R.drawable.jog_tab_target_reject,
                R.drawable.jog_tab_bar_right_reject, R.drawable.jog_tab_right_reject);
        mSelector.setOnTriggerListener(this);

        registerReceiver(mReceiver, new IntentFilter(TelephonyManager.ACTION_PHONE_STATE_CHANGED),
                Context.RECEIVER_NOT_EXPORTED);
        show(getIntent().getStringExtra(TelephonyManager.EXTRA_STATE));
    }

    /** El contacto con ese número o, si no hay, el propio número. */
    private String nameOf(String number) {
        final Uri uri = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(number));
        try (Cursor c = getContentResolver().query(uri,
                new String[] { ContactsContract.PhoneLookup.DISPLAY_NAME }, null, null, null)) {
            if (c != null && c.moveToFirst() && !TextUtils.isEmpty(c.getString(0))) return c.getString(0);
        } catch (RuntimeException e) {
            // Sin contactos o sin permiso: el número basta.
        }
        return number;
    }

    private void show(String state) {
        if (TelephonyManager.EXTRA_STATE_IDLE.equals(state)) {
            finish();
        } else if (TelephonyManager.EXTRA_STATE_OFFHOOK.equals(state) && mSince == 0) {
            mSince = SystemClock.elapsedRealtime();
            mSelector.removeLeftTab();
            ((MorphView) findViewById(R.id.shape)).settle();
            mTick.run();
        }
    }

    @Override
    public void onTrigger(View v, int whichHandle) {
        final TelecomManager telecom = getSystemService(TelecomManager.class);
        if (whichHandle == LEFT_HANDLE) {
            telecom.acceptRingingCall();
        } else if (whichHandle == RIGHT_HANDLE) {
            telecom.endCall();
        }
    }

    @Override
    public void onGrabbedStateChange(View v, int grabbedState) {
    }

    @Override
    protected void onDestroy() {
        mRoot.removeCallbacks(mTick);
        unregisterReceiver(mReceiver);
        super.onDestroy();
    }
}
