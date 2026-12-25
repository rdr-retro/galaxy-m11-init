# Over-the-air updates

> **Status: implemented in v65 and proven on a phone: v65 to v66 over Wi-Fi, 2026-12-24.** The rules, the
> boot relay and the screen were tested on a PC. No update has been published or
> installed from GitHub yet: that will be v66.

| Part | Code |
|---|---|
| Format, signature, acceptance, download folder, going back | `crates/ota` |
| Boot relay, GitHub, worker thread | `crates/galaxy-m11-init/src/ota.rs` |
| Network time | `crates/galaxy-m11-init/src/clock.rs` |
| State shared with the screen (`asteroid.os.Updates`) | `crates/vm/src/update.rs` |
| Streaming download with resume | `http::download` in `crates/vm/src/http.rs` |
| Screen | `asteroid-apps/actualizaciones` |
| Entry in About device | `add_updates_entry` in `crates/apk/src/layout.rs` |
| Building a release | `tools/galaxy-m11/make-ota.sh` |

## Goal

The owner opens **Settings > About device > Updates**, downloads the new version
over Wi-Fi and restarts. No computer and no TWRP.

v65 must be installed with TWRP, because it brings the new boot step. Later, TWRP
is only needed if the boot program or the kernel itself has to change.

## Where releases are published

Since v82 updates are published in **`rdr-retro/galaxy-m11-init`** (`RELEASES` in `ota.rs`). The source code
is developed in `rdr-retro/Asteroid-Rust`; that repository also carries the complete M11 code, generated from the
last commit with `tools/galaxy-m11/export-repo.sh CLONE`. Export, commit and push it before each release, so the
release tag points to the matching code. Never edit it by hand. Versions up to v81 look in `Asteroid-Rust`, so v82 is published in both:
it is the bridge. Do not delete `asteroid-ota-galaxy-m11-v82` there while a phone may still run v65 to v81.
From v83 on, publish only in `galaxy-m11-init`.

## Release format

That repository also has other kinds of releases (`m11-vNN`), so the name is strict:

```
tag:     asteroid-ota-galaxy-m11-vNN        regex ^asteroid-ota-galaxy-m11-v([1-9][0-9]*)$
assets:  asteroid-ota-galaxy-m11-vNN.json       manifest
         asteroid-ota-galaxy-m11-vNN.json.sig   Ed25519 signature of its exact bytes
         <sha256>.z                             one per file, zlib
```

```json
{
  "format": 1,
  "device": "galaxy-m11",
  "version": 66,
  "min_boot": 65,
  "notes": "What changes, in Spanish",
  "files": [
    { "path": "init", "sha256": "...", "size": 27951112, "download": 11800000 },
    { "path": "apps/z17-wifi.apk", "sha256": "...", "size": 33265, "download": 30000 }
  ]
}
```

`files` lists every file the update manages. The phone downloads only those whose
hash it does not already have.

## Accepting a release

List all releases and never trust GitHub's "latest". Skip drafts and
pre-releases, take the highest version, and require **all** of this:

1. The tag matches the expression exactly.
2. The manifest and signature exist with the same name.
3. The signature is valid for the public key built into the program.
4. `format` is known, `device` is `galaxy-m11`, `version` equals the tag number.
5. `version` is higher than the running one, and `min_boot` is not above the
   installed boot program.
6. Paths are `init` or `apps/<name>.apk` / `apps/<name>/<piece>.apk`. Anything
   with `..`, a leading `/` or other characters rejects the whole release.

A release that fails is ignored, with the reason in the log, and the next one is
tried. The name finds the update; the **signature** is what makes it trustworthy.

## Keys

- Ed25519. `ring` is already a dependency, through `rustls`.
- The private key stays on the owner's computer, outside the repository, with an
  offline backup. It must never be printed, committed or uploaded.
- If it is lost, a new public key has to be installed once with TWRP.

## Files on the phone

```
/data/android2rust/ota/
  vNN.new/     being downloaded; can be resumed
  vNN/         complete and checked: init, apps/, manifest and signature
  current      number of the active version
  previous     number to go back to
  attempts     version and number of its unfinished boots
  failed       last version that had to be withdrawn; it is not offered again
```

Files of an active version take priority over those with the same path in
`/data/android2rust`. The base system is never modified, which makes going back
simple.

## Downloading

1. Check free space: what is downloaded, unpacked, plus 200 MB.
2. Fetch each file over HTTPS straight to disk, resuming with `Range`.
3. Decompress with the size limit of the manifest; check size and SHA-256.
4. `fsync` files and folder, then rename `vNN.new` to `vNN`.
5. Write `current` and `previous` with a temporary file and a rename.

Send no identifier of the device or its owner. Use a generic `User-Agent`, which
GitHub requires. Its anonymous API has a request limit: check when the owner asks,
not in a loop. HTTPS needs a correct clock and the phone's may be wrong; set it
from the network first, and never disable certificate checks.

Nothing is downloaded, activated or restarted without a tap.

## Booting

`ota::relay` runs right after mounting `/data`, before opening the display, USB or
hardware:

1. Read `current`. Continue as usual if there is none, or if it is not higher
   than the version of the boot program itself.
2. Verify the manifest signature and the hash of `init`.
3. If `attempts` is 2, go back to `previous`, or to the boot program.
4. Add 1 to `attempts`, `fsync`, and `execve` the new `init`, still PID 1. The
   variable `A2R_ARRANQUE` carries the boot version and prevents a second relay.
5. After one minute with the main loop alive, the new version deletes `attempts`.
   Restarting from the menu once the home screen is shown also counts as good.

Things to keep in mind:

- `execve` ends every thread. `ota::FIRMWARE` waits for the firmware helper.
- Mounts survive: the new program must accept that they already exist.
- The boot program is always the last resort, so it must keep working on its own.
- The TWRP installer deletes `ota/`; otherwise an older update could take over.
- If `/data` cannot be read, the rescue system in `/cache` starts without updates.

## Publishing

`make-ota.sh` does steps 2 to 4:

1. Build and test the ROM as in [the ROM guide](02-m11-rom.md).
2. Collect files from an **allow list**: our program, our apps, and free apps
   whose licence was checked. Never a deny list: a forgotten app would leak.
3. Compress, hash, write the manifest and sign it.
4. Check the result with the same Rust code the phone uses.
5. Upload as a draft, download it again, check it, and publish it after telling
   the owner. Credits and licences go in the release.

Proprietary apps, stores and their services, benchmarks and vendor files are never
published. They stay on the phone and updates do not touch them.

## Settings screen

Settings is the original AOSP app. The label "About emulated device" in its
resources is changed to "About device" when it is read (`layout.rs`,
`resolve_value`), and an "Updates" entry is added to its menu. The entry sends
`android.settings.SYSTEM_UPDATE_SETTINGS`. Other installed apps also answer that
action, so `updates_page` always gives it to our screen, which has no launcher
icon. Only that app can check, download or restart.

The page shows the installed version, the motto, a check button, the notes and
size of the new version, progress, and "Restart now".

## Tests

`cargo test -p asteroid-ota` and `--test updates_screen`:

- Accepts a good release among unrelated, draft and badly named ones.
- Rejects: wrong signature, changed manifest, other device, same or older version,
  number different from the tag, dangerous paths, wrong hash, oversized file.
- Continues an interrupted download; reports lack of space.
- Power cut at each step: the phone starts with the old or the new version, never
  with a mixture.
- Two failed boots go back; one interrupted boot does not.
- Done on 2026-12-24: a real v65 phone updated itself to v66 from Settings.
- GitHub allows 60 anonymous list requests per hour and IP address. A phone and a
  development PC on the same network share them; do not spend them on tests.
