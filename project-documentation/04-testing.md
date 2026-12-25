# Testing and measuring

## Automatic tests

```bash
cargo test --workspace --exclude asteroid-app --no-fail-fast -j2
```

On 2026-12-24: 569 passed, 0 failed, 147 ignored. Ignored tests need files that
are not in the repository. Use a separate `--target-dir` and a memory cap.

## Dry run

The phone program has a test mode when it is not PID 1. The system must be at
`/android2rust` (use `bwrap` to place it):

```bash
A2R_PRUEBA="esperar 6;foto a.png;abrir com.android.settings;esperar 3;foto b.png" ./android2rust-init
```

It works natively on a PC build, or on the ARM build with `qemu-aarch64`.

| Step | Effect |
|---|---|
| `esperar S` | Wait S seconds |
| `abrir PACKAGE` | Open an app |
| `tocar X Y`, `arrastrar X0 Y0 X1 Y1 [quieto]` | Tap, drag (`quieto`: keep the finger down) |
| `inicio`, `atras`, `bloquear`, `apagado` | Home, back, lock, power menu |
| `cargador 0/1` | Charger. For the animation send 0 first, then 1 |
| `foto F.png` | Screenshot |
| `comparar NAME` | `NAME.png` (CPU), `NAME-r.png` (orders replayed), `NAME.ordenes` (for the engine) |

## CPU against GPU

After changing any drawing code, use `comparar` and feed `NAME.ordenes` to the PC
engine (`tools/galaxy-m11/gpu/pc.sh OUT`). A `M_LEE` message returns the pixels.
Differences over 8 levels need an explanation. Known and accepted: the edges of a
few recorded shapes, and the power menu shadow, which only the GPU draws.

## On the phone, over USB

`asteroid-ctl` (crate `bridge`) talks to the running system. One client at a time.

```bash
asteroid-ctl --target usb hello | perf | log 3000 | errors | launches | profile 3000
asteroid-ctl --target usb shot a.png | tap X Y | swipe X0 Y0 X1 Y1 MS | key home
asteroid-ctl --target usb launch PACKAGE | charging
asteroid-ctl --target usb run PROGRAM SECONDS ARGS @FILE
```

`run` uploads a program and runs it with full rights. It is **temporary**
(`bench.rs`) and must be removed when the GPU work ends. `@FILE` is uploaded too.

Test the exact engine of the ROM before shipping it: `vigila.c` starts it with
real pipes, sends recorded frames and checks the replies.

## Reading the numbers

Every 5 s the log has a line `fps v26: ...`:

- `presentados/s`: frames shown per second, **pauses included**. It is only the
  real frame rate during a continuous animation.
- `render medio`: time to prepare a frame. Must stay under 16.7 ms.
- `vuelta lenta: N ms`: the interface was blocked for N ms.

Wait until the log says that all apps are registered before measuring.
