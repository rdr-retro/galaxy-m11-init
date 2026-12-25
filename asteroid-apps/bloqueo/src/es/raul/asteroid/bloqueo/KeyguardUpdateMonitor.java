/*
 * Copyright (C) 2008 The Android Open Source Project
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
 * Modificado para ASTEROID (2026): la misma interfaz que en Android 2.2, con
 * los datos sacados de la API pública de Android 17.
 */

package es.raul.asteroid.bloqueo;

import android.app.AlarmManager;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioManager;
import android.os.BatteryManager;
import android.telephony.TelephonyManager;
import android.text.TextUtils;
import android.text.format.DateFormat;

import java.util.Date;
import java.util.Locale;

/**
 * Watches for updates that may be interesting to the keyguard, and provides
 * the up to date information as well as a registration for callbacks that care
 * to be updated.
 */
class KeyguardUpdateMonitor {

    private static final int LOW_BATTERY_THRESHOLD = 20;
    // El sistema la sigue enviando, pero la constante no es pública.
    private static final String ACTION_SIM_STATE_CHANGED = "android.intent.action.SIM_STATE_CHANGED";

    private final Context mContext;
    private boolean mDevicePluggedIn;
    private int mBatteryLevel = 100;
    private InfoCallback mCallback;

    /**
     * Callback for general information relevant to lock screen.
     */
    interface InfoCallback {
        void onRefreshBatteryInfo(boolean showBatteryInfo, boolean pluggedIn, int batteryLevel);
        void onTimeChanged();
        void onRingerModeChanged(int state);
        void onSimStateChanged(int simState);
        void onNextAlarmChanged();
    }

    private final BroadcastReceiver mReceiver = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            final String action = intent.getAction();
            if (Intent.ACTION_BATTERY_CHANGED.equals(action)) {
                readBattery(intent);
                if (mCallback != null) {
                    mCallback.onRefreshBatteryInfo(shouldShowBatteryInfo(), mDevicePluggedIn, mBatteryLevel);
                }
            } else if (mCallback == null) {
                return;
            } else if (AudioManager.RINGER_MODE_CHANGED_ACTION.equals(action)) {
                mCallback.onRingerModeChanged(intent.getIntExtra(AudioManager.EXTRA_RINGER_MODE, -1));
            } else if (AlarmManager.ACTION_NEXT_ALARM_CLOCK_CHANGED.equals(action)) {
                mCallback.onNextAlarmChanged();
            } else if (ACTION_SIM_STATE_CHANGED.equals(action)) {
                mCallback.onSimStateChanged(getSimState());
            } else {
                mCallback.onTimeChanged();
            }
        }
    };

    KeyguardUpdateMonitor(Context context) {
        mContext = context;
        final IntentFilter filter = new IntentFilter();
        filter.addAction(Intent.ACTION_TIME_TICK);
        filter.addAction(Intent.ACTION_TIME_CHANGED);
        filter.addAction(Intent.ACTION_DATE_CHANGED);
        filter.addAction(Intent.ACTION_TIMEZONE_CHANGED);
        filter.addAction(Intent.ACTION_BATTERY_CHANGED);
        filter.addAction(AudioManager.RINGER_MODE_CHANGED_ACTION);
        filter.addAction(AlarmManager.ACTION_NEXT_ALARM_CLOCK_CHANGED);
        filter.addAction(ACTION_SIM_STATE_CHANGED);
        final Intent battery = context.registerReceiver(mReceiver, filter, Context.RECEIVER_NOT_EXPORTED);
        if (battery != null) readBattery(battery);
    }

    private void readBattery(Intent intent) {
        final int level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, 100);
        final int scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
        mBatteryLevel = scale > 0 ? level * 100 / scale : level;
        mDevicePluggedIn = intent.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0;
    }

    void registerInfoCallback(InfoCallback callback) {
        mCallback = callback;
    }

    void removeCallback(Object callback) {
        if (mCallback == callback) mCallback = null;
    }

    void stop() {
        mCallback = null;
        mContext.unregisterReceiver(mReceiver);
    }

    boolean isDevicePluggedIn() {
        return mDevicePluggedIn;
    }

    int getBatteryLevel() {
        return mBatteryLevel;
    }

    boolean shouldShowBatteryInfo() {
        return mDevicePluggedIn || mBatteryLevel < LOW_BATTERY_THRESHOLD;
    }

    private TelephonyManager telephony() {
        return mContext.getSystemService(TelephonyManager.class);
    }

    int getSimState() {
        final TelephonyManager phone = telephony();
        return phone == null ? TelephonyManager.SIM_STATE_ABSENT : phone.getSimState();
    }

    CharSequence getTelephonyPlmn() {
        final TelephonyManager phone = telephony();
        final String name = phone == null ? null : phone.getNetworkOperatorName();
        return TextUtils.isEmpty(name) ? mContext.getString(R.string.lockscreen_carrier_default) : name;
    }

    /** Próxima alarma como la escribía Android 2.2: día corto y hora. */
    String getNextAlarm() {
        final AlarmManager alarms = mContext.getSystemService(AlarmManager.class);
        final AlarmManager.AlarmClockInfo next = alarms == null ? null : alarms.getNextAlarmClock();
        if (next == null) return null;
        final String skeleton = DateFormat.is24HourFormat(mContext) ? "EHmm" : "Ehma";
        final String pattern = DateFormat.getBestDateTimePattern(Locale.getDefault(), skeleton);
        return DateFormat.format(pattern, new Date(next.getTriggerTime())).toString();
    }
}
