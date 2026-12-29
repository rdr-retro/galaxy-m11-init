# Architecture

## Crates

| Crate | Role |
|---|---|
| `crates/dex` | Parser for DEX files (035 for Android 2, 037-041 modern). |
| `crates/vm` | The heart: interpreter, objects and GC, native methods, `android.*` framework, UI. |
| `crates/apk` | Opens APKs (zip, manifest, resources, layouts) and installs them. Contains the desktop program `apk-run`. |
| `crates/galaxy-m11-init` | PID 1 of the phone: mounts, display, touch, Wi-Fi, audio, GPU, USB. |
| `crates/bridge` | USB/desktop test protocol and its client, `asteroid-ctl`. |
| `crates/ota` | Updates: release format, signature, download folder, going back. |
| `crates/arm` | Runs ARM64 native code inside an x86-64 process (desktop). |
| `crates/power` | Battery and charger on Linux, Windows and macOS. |
| `crates/binder`, `init`, `framework` | Early phases of the port: Binder, `init.rc`, services. |
| `asteroid-apps/` | Our own apps: launcher, lock screen, Wi-Fi, updates, install apps (pick an APK in folders; `crates/vm/src/apkpick.rs`), browser, test cube. Each has a `build.sh`. |

## Useful files in `crates/vm/src`

| File | Contents |
|---|---|
| `lib.rs` | The `Vm` struct, frame production (`render_gui_if_needed`), touch dispatch, system overlays. |
| `android.rs`, `natives.rs`, `modern.rs`, `*17.rs` | Framework classes. `*17.rs` is the Android 17 profile. |
| `gui.rs`, `gui/` | Drawing: view tree, text, `Canvas2D`, status bar, lock screen, charging animation, power menu. |
| `record.rs` | Records drawing orders for the GPU. See [GPU renderer](03-gpu-renderer.md). |
| `wifi.rs`, `wifi17.rs` | Wi-Fi state shared by the hardware side and the apps. |
| `native/` | ELF linker, bionic, JNI, NDK, OpenGL ES and Vulkan for native apps. |

## API profiles

An app gets a profile from its `minSdk` and `targetSdk`
(`ApiProfile::for_app`). Behaviour that belongs to one Android version is chosen
by profile, never by app name. Data folders are separate per version
(`spaces.rs`).

## Boot on the phone

`crates/galaxy-m11-init/src/main.rs`, function `run`:

1. `first_signal`, basic mounts, firmware helper.
2. `discover_storage`: mounts `/data`, `/cache` and the SD card. The system is
   `/data/android2rust` if its `completo` file exists; otherwise the small
   rescue copy in `/cache/android2rust`. It is bind-mounted on `/android2rust`.
3. Clock, zram, display.
4. `run_launcher`: registers apps, starts the launcher and enters the main loop.
5. Background threads turn on Wi-Fi, audio and the GPU engine. They are started
   from `camera_hal.rs`, which has the vendor partitions mounted by then.

The main loop reads touch and USB input, runs due work, asks the VM for a frame
and gives it to the presenter thread ("pantalla"). An idle screen draws nothing.

## Safety net for hardware

`trial.rs` writes `/data/android2rust/<part>-probando` before starting something
that could hang the phone and removes it once it has worked. If the mark is
still there at the next boot, the attempt did not finish:

- GPU: skipped after 1 unfinished attempt (the CPU draws).
- Wi-Fi and audio: skipped after 2 in a row.
- Turning off or restarting from the menu clears the marks.

## Adding a system overlay

Copy the pattern of `gui/power_menu.rs`: a struct keeps the frame that was below
(`base`), draws itself on top while animating, and says when it is still. Hook it
in `power.rs` (`overlay_*`, `*_covers`, `overlay_moving`). Draw through helpers
that exist on both paths, such as `fill_round`, `draw_vector` and `draw_text`.

## Tasks and dark theme (v81)

- **Tasks.** Leaving an app parks all its screens as one task (`ActivityStackRecord::task`). Only the
  launcher and recents bring a task back, and always whole (`bring_task`). Inside an app a new screen is
  always new: Settings uses one class (`SubSettings`) for every page, so a class name never identifies one.
- **Dark theme.** One switch for the device, `gui::lock_dark()`: the shade's moon tile and the Settings
  switch (`UiModeManager`) both write it. It selects `-night` resources, `Configuration.uiMode` and the
  night values of `android.R` (`framework17_noche.txt`). `theme_tick` recreates the visible screen; parked
  ones are recreated when shown again. Scroll position is lost, and `configChanges` is not honoured yet.
- Apps without a dark version stay light; `material::set_dark` follows the window background, not the switch.
