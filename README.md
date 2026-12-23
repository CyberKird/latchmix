# Latchmix

A tiny Windows 11 tray volume mixer that **remembers your volume and mute settings and keeps them**.

<a href="https://ko-fi.com/joltarise"><img src="https://raw.githubusercontent.com/CyberKird/.github/main/assets/ko-fi-button.svg" alt="Support me on Ko-fi" width="200"></a>

Set Spotify to 30%, mute Discord, mute your speakers: Latchmix puts them back whenever Windows, a game or the app itself changes them, after a restart, and when a device or app shows up again.

It is written in Rust against the Win32 and Core Audio APIs directly. No runtime, no framework, no polling.

<p align="center"><img src="assets/screenshot.png" alt="The Latchmix flyout" width="380"></p>

## What it does

- **Left click** the tray icon: a flyout with every output device, each with its own volume and mute, followed by the apps playing on it. The default device comes first. A thin level bar under each slider shows the live output peak (60 dB scale). Mouse wheel over a row changes it in 2% steps. When more apps are playing than fit on screen, the wheel scrolls the list (a thin bar on the right edge shows it continues) and still sets the volume over a slider; the arrow keys scroll too.
- **Device button on each app row**: send that app to another output device, or back to "Default (follow Windows)". This is the same per-app setting as Windows' *Sound > Volume mixer*, so Windows remembers it and other tools see it. The app then appears under that output.
- **Middle click** the tray icon: mute or unmute the current output device.
- **Right click** the tray icon: pick the default output device (the active one is checked); only your click changes it, Latchmix never does it by itself. Every output keeps its own volume and app settings. The same menu has *Start with Windows*, *Update automatically* and *Check for updates now*.
- **Remembers what you set.** Moving a slider or pressing mute pins that value for that output device or for that app on that output device. Every output keeps its own settings: the same app can sit at 30% on the speakers and 80% on the headphones, and switching outputs brings back what you set there. A small pin shows next to pinned rows. Right click a row and choose *Forget saved volume and mute* to unpin it.
- **Keeps it.** Any outside change to a pinned value is reverted immediately, including the Windows volume keys and apps that reset their own volume.
- **Re-applies on start and on arrival.** Pinned values are applied at launch and whenever the device or app appears again. If Windows gives a device a new ID (driver, port or cable change), its pins are carried over by name.
- **Keyboard**: arrows move between rows, left and right change the volume (2%, hold Shift for 10%), Space or M mutes, Enter opens the device menu of an app, Esc closes.
- Follows the system light/dark theme and accent color, per-monitor DPI, and a taskbar on any edge.
- Starting it again while it is running opens the flyout of the running copy.

Volume and mute are pinned independently: muting an app does not pin its volume, and the other way around. Apps are identified by executable name, devices by their Windows endpoint ID, and an app's pin belongs to the device it plays on.

## Install

Download `latchmix.exe` from the [releases page](../../releases) (or build it, see below) and run it. There is no installer. The first time it runs it adds itself to *Start with Windows*; untick that in the tray menu if you do not want it. If you later move the exe, the next launch repoints the startup entry.

The exe is not code signed, so SmartScreen may ask for confirmation the first time.

## Updates

Off by default. *Check for updates now* in the right-click menu asks GitHub for the latest release and, if it is newer, asks before installing. Ticking *Update automatically* checks at start and every 24 hours and installs without asking, then restarts (your pins are applied again at once). Both only talk to `api.github.com` and `github.com`, over HTTPS. The download is checked against the SHA-256 published with the release before the old exe is replaced (it is kept as `latchmix.old` until the next start). The release is not code signed, so that hash only protects against a damaged download.

## Build

Requirements: Windows 10 or 11, the Rust toolchain (stable, MSVC target) and the Visual Studio Build Tools with the C++ workload.

```
cargo build --release
cargo test
```

The result is a single ~410 KB executable. The file icon and version info are embedded with `rc.exe` from the Windows SDK; if the SDK is not installed the build still works, just without them.

## Where settings live

`%APPDATA%\latchmix\prefs.tsv`, one line per pinned item: `key<TAB>volume percent<TAB>mute`. A `-` means "not pinned". Lines starting with `name:` remember device names. `picked-output` holds the output last chosen in the menu, so [Voxline](https://github.com/CyberKird/voxline) can follow it. It is plain text and safe to edit while the app is closed. Nothing is sent anywhere, except the update check described below.

## How it stays light

- Everything is event driven. Core Audio callbacks (endpoint volume, session volume and state, new sessions, device changes) only post a message to the main window, and bursts are coalesced into one. There is no polling while the flyout is closed, only a single delayed second look after a new session or a paused correction. While it is open, one 33 ms timer reads the level meters and repaints only when a bar moved.
- The flyout is one window drawn with GDI into a memory bitmap. Shapes are anti-aliased by a small signed-distance rasteriser. The bitmap and fonts are freed when the flyout closes.
- A correction loop breaker pauses enforcement for 5 seconds if something keeps fighting a pinned value.

Measured on a Ryzen 5 3600 / Windows 11 (release build):

| | Latchmix | EarTrumpet 2.3 (same PC, same time) |
|---|---|---|
| Idle CPU over 20 to 30 s | 0 ms | 0 ms |
| Private memory, idle | 2.7 MB | 54 MB |
| Working set, idle | 15 MB (up to ~26 MB after using the flyout) | 88 MB |
| Threads / handles | 6 / 211 | 19 / 958 |
| Start until message loop is idle | about 55 ms | not measured |
| CPU with the flyout open and sound playing, 10 s | below the counter resolution (16 ms) | not measured |

Working set includes shared system DLL pages, so private memory is the fairer number.

## Not implemented

- Global hotkeys, input devices (microphones), translations.
- When several processes of one app have different volumes, the row shows the first one and a change applies to all of them.

## Limitations

- A pinned value always wins. If you pin the speaker volume, the keyboard volume keys will be reverted until you forget the pin.
- Devices that only support coarse volume steps are matched within 1.5%.
- The default device switch and the per-app device setting use undocumented Windows interfaces (`IPolicyConfig` and the `AudioPolicyConfig` factory, the same ones EarTrumpet uses). The factory layout used here is the one from Windows 10 21H2 and later; on anything else the device button is hidden. Windows applies a new per-app device to a running stream for some apps and from the next stream for others.

## License

Copyright (C) 2026 CyberKird. Latchmix is free software under the [GNU General Public License v3.0 or later](LICENSE): you can read, build, share and change it, and any modified version you distribute must stay open under the same license.

Thanks to [EarTrumpet](https://github.com/File-New-Project/EarTrumpet) for the idea and for documenting how the undocumented Windows audio interfaces are laid out. No code was taken from it.
