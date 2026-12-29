package es.raul.asteroid.bloqueo;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.database.Cursor;
import android.graphics.Insets;
import android.media.AudioManager;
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
import android.widget.LinearLayout;
import android.widget.TextView;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

/**
 * La llamada. Mientras suena, la pantalla de bloqueo con las pestañas de coger y
 * colgar; al cogerla, los botones para silenciar, marcar, altavoz y retener.
 */
public class CallActivity extends Activity implements SlidingTab.OnTriggerListener {

    /**
     * Mates y oscuros, para que el blanco se lea sobre cualquiera. El fondo
     * pasa de uno a otro mientras dura la llamada (orden de Raúl 2026-12-29).
     */
    private static final int[] BACKGROUNDS = {
        0xFF46594D, 0xFF3E5163, 0xFF594A69, 0xFF6B4848, 0xFF5A573D,
        0xFF2F5A59, 0xFF67495A, 0xFF454E70, 0xFF6E4F39, 0xFF4B4F54,
    };

    /** Lo que tarda en pasar de un color al siguiente. */
    private static final long FADE = 4000;

    private View mRoot;
    private int mFirst, mBack;
    private long mFadeStart;
    private TextView mState;
    private SlidingTab mSelector;
    /** Cuándo se descolgó; 0 mientras suena. */
    private long mSince;
    private boolean mHeld, mDialing;
    private AudioManager mAudio;
    private CallButton mMute, mKeys, mSpeaker, mHold;
    private String mName;
    private final StringBuilder mTyped = new StringBuilder();
    /** El fondo de la última llamada: la siguiente no lo repite. */
    private static int sLast = -1;

    private final BroadcastReceiver mReceiver = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            mHeld = intent.getStringExtra("asteroid.held") != null;
            mDialing = intent.getStringExtra("asteroid.dialing") != null;
            show(intent.getStringExtra(TelephonyManager.EXTRA_STATE));
        }
    };

    private final Runnable mTick = new Runnable() {
        @Override
        public void run() {
            showTime();
            mRoot.postDelayed(this, 1000);
        }
    };

    private final Runnable mFade = new Runnable() {
        @Override
        public void run() {
            fade();
            // Entre dos colores hay pocos tonos: más a menudo no se notaría.
            mRoot.postDelayed(this, 60);
        }
    };

    private void fade() {
        final long at = SystemClock.uptimeMillis() - mFadeStart;
        final int step = (int) (at / FADE);
        final int from = BACKGROUNDS[(mFirst + step) % BACKGROUNDS.length];
        final int to = BACKGROUNDS[(mFirst + step + 1) % BACKGROUNDS.length];
        final int k = (int) (at % FADE * 256 / FADE);
        final int rb = ((from & 0xFF00FF) * (256 - k) + (to & 0xFF00FF) * k) >>> 8 & 0xFF00FF;
        final int g = ((from & 0xFF00) * (256 - k) + (to & 0xFF00) * k) >>> 8 & 0xFF00;
        final int back = 0xFF000000 | rb | g;
        if (back == mBack) return;
        mBack = back;
        mRoot.setBackgroundColor(back);
        getWindow().setStatusBarColor(back);
        getWindow().setNavigationBarColor(back);
        if (mMute == null) return;
        mMute.setBack(back);
        mKeys.setBack(back);
        mSpeaker.setBack(back);
        mHold.setBack(back);
    }

    private void showTime() {
        final long s = (SystemClock.elapsedRealtime() - mSince) / 1000;
        final String time = s / 60 + ":" + (s % 60 < 10 ? "0" : "") + s % 60;
        mState.setText(getString(mHeld ? R.string.call_held : R.string.call_active, time));
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setShowWhenLocked(true);
        setTurnScreenOn(true);
        setContentView(R.layout.call_screen);
        mRoot = findViewById(R.id.root);
        int pick = (int) (Math.random() * BACKGROUNDS.length);
        if (pick == sLast) pick = (pick + 1) % BACKGROUNDS.length;
        sLast = pick;
        mFirst = pick;
        mFadeStart = SystemClock.uptimeMillis();
        fade();
        mRoot.postDelayed(mFade, 60);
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
            bars.setSystemBarsAppearance(0, light);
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
        mName = TextUtils.isEmpty(number) ? getString(R.string.call_unknown) : nameOf(number);
        ((TextView) findViewById(R.id.caller)).setText(mName);
        mState = (TextView) findViewById(R.id.call_state);
        mState.setText(R.string.call_incoming);

        mSelector = (SlidingTab) findViewById(R.id.tab_selector);
        // Mismo estilo de tiradores que la pantalla de bloqueo
        // (orden de Raúl 2026-12-29): píldora alargada 350x80dp
        // hasta el texto, gaussiano ligero blur=3, iconos y
        // texto por encima nítidos sin sombra, sin punta, sin
        // skins y sin solaparse. Sin la feature van sólidos.
        mSelector.setLiquidGlass(true, true);
        mSelector.setHoldAfterTrigger(true, true);
        mSelector.setLeftHintText(R.string.call_answer);
        mSelector.setLeftTabResources(R.drawable.ic_jog_dial_answer, R.drawable.jog_tab_target_answer,
                R.drawable.jog_tab_bar_left_answer, R.drawable.jog_tab_left_answer);
        mSelector.setRightHintText(R.string.call_hang_up);
        mSelector.setRightTabResources(R.drawable.ic_jog_dial_reject, R.drawable.jog_tab_target_reject,
                R.drawable.jog_tab_bar_right_reject, R.drawable.jog_tab_right_reject);
        mSelector.setOnTriggerListener(this);

        mAudio = getSystemService(AudioManager.class);
        buildControls(mBack);
        buildKeypad();
        registerReceiver(mReceiver, new IntentFilter(TelephonyManager.ACTION_PHONE_STATE_CHANGED),
                Context.RECEIVER_NOT_EXPORTED);
        mDialing = getIntent().getStringExtra("asteroid.dialing") != null;
        show(getIntent().getStringExtra(TelephonyManager.EXTRA_STATE));
    }

    private CallButton control(LinearLayout row, int icon, int label, int back) {
        final CallButton b = new CallButton(this);
        b.setAction(icon, label, back);
        row.addView(b, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1));
        b.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                onControl((CallButton) v);
            }
        });
        return b;
    }

    private void buildControls(int back) {
        final LinearLayout row = (LinearLayout) findViewById(R.id.controls);
        mMute = control(row, R.drawable.ic_call_mute, R.string.call_mute, back);
        mKeys = control(row, R.drawable.ic_call_keypad, R.string.call_keypad, back);
        mSpeaker = control(row, R.drawable.ic_call_speaker, R.string.call_speaker, back);
        mHold = control(row, R.drawable.ic_call_hold, R.string.call_hold, back);
        final CallButton end = (CallButton) findViewById(R.id.end);
        end.setSolid(R.drawable.ic_jog_dial_reject, R.string.call_hang_up, getColor(R.color.reject));
        end.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                getSystemService(TelecomManager.class).endCall();
            }
        });
    }

    private void onControl(CallButton b) {
        if (b == mMute) {
            mAudio.setMicrophoneMute(!mAudio.isMicrophoneMute());
            b.setOn(mAudio.isMicrophoneMute());
        } else if (b == mSpeaker) {
            mAudio.setSpeakerphoneOn(!mAudio.isSpeakerphoneOn());
            b.setOn(mAudio.isSpeakerphoneOn());
        } else if (b == mHold) {
            // Se enciende cuando la red lo confirma.
            mAudio.setParameters("call_hold=1");
        } else {
            final boolean open = !b.isOn();
            b.setOn(open);
            findViewById(R.id.shape).setVisibility(open ? View.GONE : View.VISIBLE);
            findViewById(R.id.keypad).setVisibility(open ? View.VISIBLE : View.GONE);
            if (!open) mTyped.setLength(0);
            ((TextView) findViewById(R.id.caller)).setText(mName);
        }
    }

    private void buildKeypad() {
        final String[] keys = { "1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#" };
        final String[] letters = { "", "ABC", "DEF", "GHI", "JKL", "MNO", "PQRS", "TUV", "WXYZ", "", "+", "" };
        final float dp = getResources().getDisplayMetrics().density;
        final int gap = (int) (4 * dp);
        final LinearLayout pad = (LinearLayout) findViewById(R.id.keypad);
        LinearLayout row = null;
        for (int i = 0; i < keys.length; i++) {
            if (i % 3 == 0) {
                row = new LinearLayout(this);
                pad.addView(row, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, (int) (72 * dp)));
            }
            final String key = keys[i];
            final CallButton b = new CallButton(this);
            b.setKey(key, letters[i]);
            b.setOnClickListener(new View.OnClickListener() {
                @Override
                public void onClick(View v) {
                    mAudio.setParameters("call_tone=" + key);
                    mTyped.append(key);
                    final int from = Math.max(0, mTyped.length() - 14);
                    ((TextView) findViewById(R.id.caller)).setText(mTyped.substring(from));
                }
            });
            final LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1);
            at.setMargins(gap, gap, gap, gap);
            row.addView(b, at);
        }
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
        } else if (TelephonyManager.EXTRA_STATE_OFFHOOK.equals(state)) {
            mHold.setOn(mHeld);
            if (mSince != 0) {
                showTime();
                return;
            }
            mSelector.setVisibility(View.GONE);
            findViewById(R.id.controls).setVisibility(View.VISIBLE);
            findViewById(R.id.end).setVisibility(View.VISIBLE);
            if (mDialing) {
                // La figura sigue moviéndose hasta que contesten.
                mState.setText(R.string.call_dialing);
                return;
            }
            mSince = SystemClock.elapsedRealtime();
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
        mRoot.removeCallbacks(mFade);
        unregisterReceiver(mReceiver);
        super.onDestroy();
    }
}
