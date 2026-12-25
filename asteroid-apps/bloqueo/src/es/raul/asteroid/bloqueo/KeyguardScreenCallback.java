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
 * Modificado para ASTEROID (2026): solo lo que usa la app.
 */

package es.raul.asteroid.bloqueo;

import android.content.res.Configuration;

/** Within a keyguard, there may be several screens that need a callback to the host. */
interface KeyguardScreenCallback {
    /** Transition to the unlock screen. */
    void goToUnlockScreen();

    /** The user is interacting with the device: keep the screen on. */
    void pokeWakelock();

    /** Recreate the view for the new configuration. */
    void recreateMe(Configuration config);
}
