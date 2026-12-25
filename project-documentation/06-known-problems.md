# Known problems and lessons

## Open on 2026-12-24 (v64)

| Problem | What is known |
|---|---|
| Pause after booting | Registering big apps blocks the interface: WhatsApp 8.5 s, the store's services 2.6 s in v64. v65 fixes a weak hash (WhatsApp 700 to 145 ms on a PC) and waits until nobody touches the phone; to be measured. |
| Empty "Device name" dialog | Settings > About device > Device name opens a box without content. |
| The app store hangs when opened | About 3 minutes in the emulator, then the system closes it. Sign-in also needs the web engine, which the ROM does not include. |
| No sound | The sound card is detected and has its nodes. Playback is not connected to `AudioTrack` or `MediaPlayer`. |
| Camera, unproven parts | The app works with a simulated engine; its GPU preview still has to be seen on a phone. No video or torch. See [07-camera](07-camera.md). |
| No 3D in 64-bit apps | Only 32-bit drivers. See [GPU renderer](03-gpu-renderer.md). |
| Settings is in English | `Locale.getDefault` returns en-US; only our own apps use Spanish. |
| Settings is near the frame limit | 12-18 ms to prepare each frame. |
| Test program over USB | Any computer connected by cable can run programs. Remove `bench.rs`, `put` and `run` when the GPU work ends. |

## Lessons

- **Test the thing you ship.** The v62 engine passed with a test program that
  threw its replies away. The real one failed at the first reply.
- **A safety net can be the bug.** One boot cut short turned Wi-Fi off in v63.
  Count consecutive failures and let the owner turn it on by hand.
- **Test with the real contents.** The first v62 dry run passed because the script
  had left out the new apps.
- **"0 networks" may be the router.** The M11 only sees 2.4 GHz Wi-Fi.
- **A hash map can be the slow part.** The unmixed low bits of `FxHasher` made
  thousands of short class names collide. Measure before restructuring.
- **Heavy work goes after the first frame**, and never on the interface thread if
  it can be avoided.
- **Memory is limited** on the phone and on the development PC. Set a cap and run
  one heavy job at a time.
- **Keep the last two ROMs.** One to use and one to go back to.

- **Run the ARM build, not only the native one, before a release.** v66 passed every
  native test and still crashed on ARM: the stub for missing system functions had its
  three `ldr` offsets wrong by 4 bytes. Only code for ARM showed it.
- **Check saved files with an independent reader** (size, pixels, EXIF), not by eye.
