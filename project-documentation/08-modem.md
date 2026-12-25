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

## Calls and sound

- Voice is QMI service 9. Indication `0x2E` carries the call list (TLV 1) and numbers (TLV 0x10); `0x2F`
  asks for the same. `0x20` dials, `0x21` ends and `0x22` answers; the last two take the call id in TLV 1. (v86 had them off by one.)
- The network moves the phone from LTE to UMTS for the call and back afterwards (CSFB). There is no VoLTE.
- `vm/src/phone.rs` holds the call; `Vm::call_tick` opens `CallActivity` (lock screen app) over everything.
- `sound.rs` talks to ALSA directly. This M11 has none of the external amplifiers its device tree lists:
  the speaker is `SPK` on the PMIC codec, reached through `PRI_MI2S_RX` (see `mixer_paths_mtp.xml`).
- Call audio does not pass through us: open and start `pcmC0D34` (VoiceMMode1) in both directions and keep it open.
  Its period must be 2048 to 4096 bytes. Without the vendor's ACDB calibration the DSP refuses the default echo
  canceller (`Set topology commit failed`), so set `Voice Topology Disable` = {1, 0x11C05000} before every call.
  These voice controls are write-only: reading them returns EPERM, which must be ignored.
- In-call controls: the call screen uses `AudioManager` (`setParameters("call_hold=1")`, `"call_tone=<key>"` for what has
  no public API). DTMF is `0x29` to start (TLV 1: call id, digit) and `0x2A` to stop (call id): the modem rejects burst DTMF `0x28` with error 24; hold/resume is `0x31` with 3; end all is `0x31` with 8.
  Never log the digits. Hands-free uses `SPK` and the top microphone (`INP3` through `ADC2`).

## Rules that must not be broken

- `modemst1`, `modemst2`, `fsg` and `fsc` hold the IMEI and calibration. **Open them read-only.** Modem writes
  go to an in-memory overlay that is lost on reboot. Losing these partitions cannot be undone.
- Never log or store IMEI, IMSI, ICCID, phone number, operator name or a SIM PIN.
- Power-on is guarded by `trial::begin("modem", 2)`.

## Outgoing calls and the call log (v90)

Only `es.raul.asteroid.telefono` may dial (`TelecomManager.placeCall` → `Order::Dial` → `0x20`, TLV 1 = number). Other apps'
`ACTION_DIAL`/`ACTION_CALL` open it with the number filled in; the person presses call. Outgoing states 1, 4, 5 and 10 are
`CallState::Dialing`, and the voice path opens there so the network's ringback is heard. The log is
`data/system/llamadas` (mode 600, `crates/vm/src/calls17.rs`), readable only by the phone app and the call screen.
Never write numbers to the system log.

## Not done yet

SIM PIN entry, SMS (WMS), mobile data (WDS over `rmnet_ipa0`), `*`/`#` service codes, contact names.
