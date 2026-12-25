# Camera (Galaxy M11)

> **Status, 2026-12-24 (v69):** proven on a real phone with v68: the live image
> of the rear camera is upright, centred and sharp, and a 4208x3120 photo taken
> in the app was saved. v69 removes stretched edges around the live image.
> Not yet confirmed on a phone: front camera in the app, tap to focus.

## Pieces

| Piece | Where | Job |
|---|---|---|
| `camara-motor` | `tools/galaxy-m11/camera/motor.c` | 32-bit process. Loads the vendor camera driver directly, without binder, and obeys text orders on stdin. |
| Supervisor | `crates/galaxy-m11-init/src/camera.rs` | Starts it (up to 4 times), and carries orders and answers. |
| Host side | `crates/vm/src/camera.rs` | Queue between the VM and the engine; CAMERA permission. |
| Java layer | `asteroid-framework/camara`, built to `crates/vm/assets/camara.dex` | `android.hardware.camera2`, `ImageReader`, and the old `Camera` on top of it. Android 17 profile only. |
| Gallery | `crates/vm/src/photos17.rs` | `MediaStore` rows, pending items, output streams. |
| JPEG | `crates/vm/src/pictures17.rs` | `BitmapFactory` (reduced while reading) and `Bitmap.compress`. |

Preview buffers never touch the CPU: the camera engine sends them to `gpu-motor`
as file descriptors over a socket pair (`A2R_CAMARA`, `A2R_GPU`), and the view
tree only records a CAMERA operation. On the PC the preview is therefore black.

## Facts worth knowing

- Camera 0 is the rear one (4208x3120, turn 90), camera 1 the front one (3264x2448, turn 270).
- Preview sizes that work: 1440x1080, 1920x1080, 1280x720, 640x480. Not 1280x960.
- The first open after a boot takes about 7 s, because the sensors are probed.
- The device reports the LEGACY level, so the app uses its simplest path.
- A photo must carry the timestamp of its frame, or the app waits for ever.
- `TZ` is passed as a POSIX value: the driver writes the time in the EXIF data.

## Photo viewer

The app's film strip places every photo at full size and shrinks it with
`setScaleX/Y` around a pivot. `ViewNode.turn` carries that to the painter, and
`app_drag` (`touch17.rs`) gives the strip the whole gesture, so swiping works.
A strip asks its parents not to take the finger; ignoring
`requestDisallowInterceptTouchEvent` makes swipes do nothing.

## Left

Video, torch, YUV readers, `SurfaceView` previews, repeating property animations.
