# ASTEROID project documentation

> **We interpret, we do not copy.** («Nosotros interpretamos, no copiamos»)

This folder explains how ASTEROID works and how to keep building it. It is
written for whoever continues the project, human or AI, with no earlier context.
Everything here was checked against the code on **2026-12-24 (ROM v64, and v65 in progress)**. The
code wins if they disagree: fix the document in the same commit.

## What ASTEROID is

A compatibility layer in Rust that runs original Android apps (2.0 to 17). It has
its own Dalvik bytecode interpreter and its own implementation of the Android
framework, so there is no Android underneath. It runs as:

- a desktop window on Linux (`./run.sh`, binary `apk-run`);
- the whole system of a Samsung Galaxy M11 (SM-M115F), where our program is
  PID 1 and only the kernel and the vendor drivers belong to the phone.

## Read in this order

1. [Architecture](01-architecture.md): crates, main loop, where things live.
2. [Building and installing the M11 ROM](02-m11-rom.md).
3. [GPU renderer](03-gpu-renderer.md): how the screen is drawn at 60 fps.
4. [Testing and measuring](04-testing.md).
5. [Over-the-air updates](05-ota-updates.md): proven on a phone (v65 to v66).
6. [Known problems and lessons](06-known-problems.md).
7. [Camera](07-camera.md): engine, camera2 layer, photos.
8. [Modem and SIM](08-modem.md): power-on, QMI services, read-only partition rule.

Older material, in Spanish: `docs/` (one `galaxy-m11-vNN-pasos.md` per ROM,
`asteroid-bridge.md`, `native.md`, `perfiles-api.md`) and `PORTING.md`.

## Rules that are not negotiable

- **Honest device.** Never forge integrity, licence or certification checks. The
  device identifies itself as asteroid-rust.
- **Legal.** Do not commit or publish proprietary apps, the phone's Samsung or
  Qualcomm files, or anything whose licence does not allow it. This repository
  is public. Credits go in `NOTICE`; our own code is CC BY-NC-SA 4.0.
- **Private.** No passwords, accounts, phone numbers, network names or MAC
  addresses in code, logs, documents or commits.
- **The owner installs.** Flashing the phone is done by the owner through TWRP.
  Over USB, read, measure and drive the interface; do not flash or delete.
- **All Android versions live together**, isolated, in one system. Android 2.0
  support is never dropped to make a newer version easier.
- **Measure on the phone.** Speed on a PC says nothing about the M11.
- **Report what happened.** Say what was tested, what was not, and what failed.

## Conventions

- Code comments, logs, commit messages and `docs/` are in Spanish; this folder
  is in English. The owner speaks Spanish.
- Work happens on the branch `apk-open`.
- Each ROM has one number (`v64`). Raise it for every build given to the owner.
