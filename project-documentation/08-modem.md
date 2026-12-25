# 08 — Modem and SIM (Galaxy M11)

Code: `crates/galaxy-m11-init/src/modem.rs` (hardware side) and `crates/vm/src/phone.rs` (shared state read by
the status bar, the lock screen and `TelephonyManager`). Bench programs: `tools/galaxy-m11/radio/`.

## Power-on sequence

1. Open an `AF_MSM_IPC` (27) socket and issue the security-rules ioctl. It returns an error, but closing the
   socket releases the kernel lock; without it every `sendto` blocks forever in `wait_for_irsc_completion`.
2. Serve QMI service 14 (remote file system). The modem asks for its partitions through it and data moves
   through the `rmtfs` UIO window (uncached: 4-byte aligned accesses only).
3. Mount the `modem` partition read-only, point `firmware_class.path` at its `image` directory, and hold
   `/dev/subsys_modem` open. Closing it powers the modem down.
4. DMS (2) `0x2E` sets the operating mode: 0 online, 1 low power (airplane mode).
5. Poll UIM (11) `0x2F` card status, NAS (3) `0x24` serving system and `0x4F` signal info.

## Rules that must not be broken

- `modemst1`, `modemst2`, `fsg` and `fsc` hold the IMEI and calibration. **Open them read-only.** Modem writes
  go to an in-memory overlay that is lost on reboot. Losing these partitions cannot be undone.
- Never log or store IMEI, IMSI, ICCID, phone number, operator name or a SIM PIN.
- Power-on is guarded by `trial::begin("modem", 2)`.

## Not done yet

SIM PIN entry, SMS (WMS), mobile data (WDS over `rmnet_ipa0`), voice calls with audio, incoming-call screen.
