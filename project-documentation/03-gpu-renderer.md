# GPU renderer

Goal: the GPU draws everything; the CPU only paints until the engine is ready or
if it fails.

## How a frame travels

```
app / system UI -> gui.rs -> record.rs (list of orders) -> pipe -> motor.c -> screen
```

1. With `record::set_recording(true)`, a `Framebuffer` stores orders (`Op`,
   112 bytes) instead of pixels.
2. `gpu.rs` sends the scene to a separate 32-bit process, the *engine*.
3. The engine (`tools/galaxy-m11/gpu/motor.c`) draws with OpenGL ES into buffers
   the display reads directly, and presents them from its own thread.

It is a separate process because the phone only has 32-bit Adreno drivers and
our program is 64-bit.

## Wire format

`tools/galaxy-m11/gpu/orden.h` and `Op`/`Wire` in `record.rs` describe the same
bytes. **Change both together.** Messages to the engine: new texture, delete
texture, frame, read pixels. Replies on stdout: ready, frame done, pixels.

Only replies may go to stdout. In v62 a debug trace shared it, the engine was
rejected and the CPU drew everything. Diagnostics go to stderr; the trace in
`rastro.c` is off unless `RASTRO` is set.

## Orders

| Kind | Draws |
|---|---|
| 0 colour, 1 image, 2 mask | Rectangle, picture, one-byte coverage tinted with a colour |
| 3 round, 4 shadow, 5 ring, 6 line | Shapes calculated in the shader |
| 7 layer | A screen-sized picture made earlier in the frame, with matrix and opacity |

Blur is a chain of layers: shrink to an eighth, Gaussian in two passes, enlarge
(`rec_blurred`).

## What makes it fast

- One small shader per kind. A single shader for everything was ten times slower
  on this GPU (30 fps).
- Rounded shapes are split into a plain interior and costly edges.
- Layers have a 64-bit key: unchanged ones are not drawn again.
- Orders covered by something opaque are dropped.
- Textures are cached by content; images are sent once.

## App canvases

`Canvas2D` calls from custom views are recorded too (functions `canvas_*` in
`record.rs`). The target image has a size but no pixels while it is recorded.
Something that cannot be recorded calls `give_up`: the orders so far are painted
into real pixels and the CPU continues. The result must look the same on both
paths.

## Driver facts that cost time to find

- Loader: `/system/bin/bootstrap/linker`, with
  `LD_LIBRARY_PATH=/system/lib/bootstrap:/vendor/lib/egl:/vendor/lib:/system/lib`.
- Nodes: `/dev/kgsl-3d0` and `/dev/ion`.
- `ro.board.platform` must be answered `msm8953`, or a wrong gralloc is chosen.
- Buffers come from `gralloc1` through `EGL_NATIVE_BUFFER_ANDROID`; `dma_buf`
  import is not supported.
- Present with `MSMFB_ATOMIC_COMMIT`, pipe 8, **always with an output layer**:
  without it this kernel crashes.

## Results on the phone

Preparing a frame, v62 (CPU) against v63 (GPU): home pages 23 to 4 ms, app drawer
55 to 5 ms, Settings 27 to 12-18 ms. The limit for 60 fps is 16.7 ms. The battery
animation holds 60.0 fps in v64.

## Not done

3D for 64-bit apps. Options, in order: Mesa/Freedreno built for 64-bit with its
KGSL backend (Adreno 506 is supported by Mesa; the combination with this kernel
is unproven), 64-bit vendor drivers from a similar phone (cannot be published),
or a bridge to the 32-bit engine.
