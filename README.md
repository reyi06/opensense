<div align="center">

![OpenSense](resources/banner.png)

**Fan, performance and lighting control for Acer Nitro and Predator laptops.**<br>
An open-source replacement for NitroSense and PredatorSense.

[![Build](https://github.com/archivesteak/opensense/actions/workflows/build.yml/badge.svg)](https://github.com/archivesteak/opensense/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/archivesteak/opensense?label=Release&color=blue)](https://github.com/archivesteak/opensense/releases/latest)
[![License](https://img.shields.io/github/license/archivesteak/opensense?label=License&color=C4282D)](LICENSE)
[![Downloads](https://img.shields.io/github/downloads/archivesteak/opensense/total?label=Downloads)](https://github.com/archivesteak/opensense/releases)
[![Stars](https://img.shields.io/github/stars/archivesteak/opensense?label=Stars&style=flat&color=yellow)](https://github.com/archivesteak/opensense/stargazers)

[**Download**](https://github.com/archivesteak/opensense/releases/latest) •
[Features](#features) •
[Supported laptops](#supported-laptops) •
[Building](#building)

**English** |
[Bahasa Indonesia](docs/README-id.md) |
[Deutsch](docs/README-de.md) |
[Español](docs/README-es.md) |
[Français](docs/README-fr.md) |
[Polski](docs/README-pl.md) |
[Português (Brasil)](docs/README-pt-BR.md) |
[Tiếng Việt](docs/README-vi.md) |
[Türkçe](docs/README-tr.md) |
[Русский](docs/README-ru.md) |
[Українська](docs/README-uk.md) |
[简体中文](docs/README-zh-CN.md) |
[繁體中文](docs/README-zh-TW.md)

Help translate OpenSense and this page into your language: see [Translations](#translations).

</div>

## About this fork

This is [reyi06](https://github.com/reyi06)'s fork of [OpenSense](https://github.com/archivesteak/opensense), tailored
to an **Acer Nitro AN515-57** (i5-11400H, RTX 3050 Ti Laptop GPU, BIOS V1.22). `main` carries the fork's changes and
everything below still applies. Not affiliated with or endorsed by Acer or the OpenSense project.

What this fork adds on top of upstream:

- **Fan profiles** in the tray, on the Fans page and in the Fan profile card: **Balanced, Muted, Whisper, Chill** in
  that order, each setting Custom mode with a boost curve per chip (CPU and GPU). The curves live in
  `%APPDATA%\OpenSense\fan-profiles.json` as `[temperature °C, boost %]` points and are read on every selection and
  render, so they can be edited there or with **Edit curves → Save** on the Fans page. A profile or chip left out
  keeps its default; broken JSON falls back to the defaults (logged once).
- **CPU modes** in the tray and on the Dashboard: **Away, Auto, Max** in that order, written to Windows' Maximum
  processor state (`PROCTHROTTLEMAX`) on the active power plan. Away caps the CPU at 40 % (90 % while the local
  Bedrock server at `127.0.0.1:19142` reports players) and closes a configured list of apps; Auto allows 99 % at
  idle and 100 % while the CPU is busier than 40 %, dropping back below 30 %; Max keeps 100 %. The mode and Away's
  saved values persist in `%APPDATA%\OpenSense\cpu-mode.json`.
- **Instrument-panel Dashboard**: the CPU and GPU temperature graphs full width, CPU on top, each with a line at the
  current temperature and a readout on hover; the fan cards below, each with the chip temperature beside the rotor.
  The panel scales to the window (85 % width, centred); the Cooling and Performance cards moved to the Fans page.
  **Borderless fullscreen** (F11, Escape, the Dashboard button or the tray) fills the monitor without a title bar.
- **Boot logo**: a generated white-on-black `zwcxi` boot logo (Dune Rise wordmark, SIL OFL 1.1, licence in
  [`boot-logo/fonts`](boot-logo/fonts/)) with its generator script in [`boot-logo/`](boot-logo/).
- **Windows App SDK 2.7.2 runtime**: [`vendor/windows-reactor-setup`](vendor/windows-reactor-setup) raises the staged
  runtime from 2.6.4 to 2.7.2 through `[patch.crates-io]`, fixing garbled rendering after moving the window between
  displays with different scaling ([microsoft-ui-xaml#12464](https://github.com/microsoft/microsoft-ui-xaml/issues/12464)).
- **Update checks** point at this fork's releases (none are published), so in-app updates cannot replace the fork
  with upstream builds.

Build it like upstream: `cargo build --workspace --release` (Rust 1.100+ with the MSVC toolchain on Windows).

## Features

- **Real temperatures.** CPU and GPU are read from the chips themselves, like HWiNFO and ThrottleStop do, with 5-minute graphs.
- **Fan control.** Auto, which OpenSense speeds up when the laptop gets hot (unless you turn that off), Max, or Custom: speed added to each fan, fixed or following a curve you draw. On laptops that have them, the firmware's own fan curve can be made faster and DustDefender blows the dust out.
- **Safe by default.** Anti-throttle brings the fans up to full speed as the processor nears its throttling point, and the firmware takes over again if a sensor or OpenSense stops.
- **Performance.** Operating modes, CoolBoost, GPU overclock for each mode and Windows power plans. The Mode key switches between the modes, and battery power has its own mode. On 2024 and later Predators, Acer's own GPU overclock for each mode is added on top.
- **Lighting.** Static colours per keyboard zone, or Breathing, Neon, Wave, Shifting, Zoom, Meteor and Twinkling effects. Light bars, the Infinity Mirror, the InfiniteRing, the lid logo and the Turbo and Mode keys too, each with its own effects. Per-key keyboards and the MagForce keys take a colour for each key, and effects of their own.
- **Keyboard and display.** Backlight auto-off, Windows-key lock, Fn lock, LCD overdrive and the GPU (MUX) switch.
- **Battery.** Battery health (how much capacity is left, and charge cycles), stop charging at 80%, battery calibration and charging USB devices while the laptop is off.
- **Startup.** The boot animation and sound, and your own boot logo on laptops that support it.
- **BIOS settings.** On laptops whose BIOS offers them (the 2025 Predators), every BIOS setting can be changed on the **System** page once you allow it in **Settings**. Dangerous ones have a switch of their own.
- **No admin prompts.** A small background service applies your settings from startup, and the NitroSense key opens the app.
- **Your language.** 36 languages, following Windows or chosen in Settings.

OpenSense asks the firmware what your laptop has and shows only what it supports.

## Installation

Download the latest version from [**Releases**](https://github.com/archivesteak/opensense/releases/latest) (Windows 10 2004 or later, 64-bit):

- **`OpenSense-<version>-Setup-x64.exe`**: the installer. It includes everything OpenSense needs and keeps itself up to date.
- **`OpenSense-<version>-Portable-x64.zip`**: no installation. It asks for administrator rights and controls the laptop only while it's open.
  It doesn't include the PawnIO driver, so until you install it separately from [PawnIO's releases](https://github.com/namazso/PawnIO.Setup/releases/latest), the CPU temperature comes from the laptop's firmware, which is less exact.

> [!NOTE]
> Turn off NitroSense (or uninstall it) before using OpenSense, otherwise the two will fight over the fans.

## Supported laptops

Acer laptops with the gaming firmware interface that NitroSense and PredatorSense use.

OpenSense was developed on a **Nitro 5 AN515-57**.

Tried it on another model? [Open an issue](https://github.com/archivesteak/opensense/issues) and paste the diagnostics from **Settings → Troubleshooting → Copy**.

## Translations

OpenSense uses the Windows display language, or the one picked in **Settings → Appearance → Language**. No native speaker has checked the translations yet, so corrections are welcome.

The app's text is in `crates/opensense-app/Strings/<language>/Resources.resw`, with a note on each string in the English file; `cargo test` checks that every translation has all the strings and placeholders. This page's translations are in [`docs`](docs).

## Building

You need [Rust](https://rustup.rs) 1.100 or later with the MSVC toolchain on Windows.

```powershell
cargo build --workspace
cargo test --workspace
```

Every push is built, tested and packaged by [GitHub Actions](.github/workflows/build.yml), which also shows how the installer is made with [cargo-packager](https://github.com/crabnebula-dev/cargo-packager). Pushing a `v1.2.3` tag publishes a release.

## Credits

- [PawnIO](https://pawnio.eu): the signed driver that reads CPU temperatures (its modules are LGPL-2.1)
- [Windows App SDK](https://github.com/microsoft/WindowsAppSDK), [windows-rs](https://github.com/microsoft/windows-rs) and the [Windows Community Toolkit](https://github.com/CommunityToolkit/Windows)
- [serde](https://serde.rs), [jiff](https://github.com/BurntSushi/jiff) and [zip](https://github.com/zip-rs/zip2)

## License

OpenSense is licensed under the [GNU General Public License v3.0 or later](LICENSE).

It is an independent project, written from interoperability analysis, and contains no Acer code. It is not affiliated with or endorsed by Acer. Acer, Nitro, Predator and NitroSense are trademarks of Acer Inc.
