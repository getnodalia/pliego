<div align="center">
  <a href="https://getnodalia.com">
    <img src="https://raw.githubusercontent.com/getnodalia/nodalia-web/main/assets/brand/nodalia-wordmark-badge.svg" width="150" alt="Nodalia">
  </a>
  <br><br>
  <img src="https://raw.githubusercontent.com/getnodalia/pliego/main/assets/app-icon/hicolor/512x512/apps/dev.danielmiguelt.Pliego.png" width="192" alt="Pliego">
  <h1>Pliego</h1>
  <p><strong>The editorial layout application of the Nodalia suite.</strong></p>

  <p>
    <img src="https://img.shields.io/badge/status-early%20stage-orange" alt="Early stage">
    <img src="https://img.shields.io/badge/Rust-native-dea584?logo=rust&logoColor=black" alt="Native Rust">
    <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2ea44f" alt="MIT OR Apache-2.0">
  </p>

  <p>
    <a href="#overview">Overview</a> ·
    <a href="#build-and-run">Build</a> ·
    <a href="#project-status">Status</a> ·
    <a href="#the-nodalia-suite">Suite</a> ·
    <a href="#license">License</a>
  </p>
</div>

---

## Overview

**Pliego** is the editorial layout application of [Nodalia](https://getnodalia.com): a native app written in Rust,
with no account and no cloud. It runs on Linux, macOS and Windows.

<p align="center">
  <img src="https://raw.githubusercontent.com/getnodalia/nodalia-web/main/assets/screens/pliego/pliego-dark.jpg" width="900" alt="The sample magazine open in Pliego in the dark theme, with the column grid and the Properties panel">
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/getnodalia/nodalia-web/main/assets/screens/pliego/pliego-light.jpg" width="440" alt="The same magazine in the light theme">
  <img src="https://raw.githubusercontent.com/getnodalia/nodalia-web/main/assets/screens/pliego/pliego-home-light.jpg" width="440" alt="Pliego's start screen">
</p>

> [!IMPORTANT]
> **Pliego is at an early stage.** Keep a copy of documents that matter. Packages for Linux,
> macOS and Windows are on the [releases page](https://github.com/getnodalia/pliego/releases/latest),
> and its page is [getnodalia.com/pliego](https://getnodalia.com/pliego).

## Build and run

You need a recent stable Rust toolchain.

```bash
git clone https://github.com/getnodalia/pliego.git
cd pliego
cargo run --release -p pliego
```

## Project status

| Area | State |
|---|---|
| Package and binary names | Done: the desktop binary is called `pliego` |
| App icon | Done: the face of Benjamin Franklin, with two more drawings to choose in Preferences |
| Nodalia interface | Done: Nodalia Design with the creator suite's app bar and Home, NDL window controls and the desktop's global menu on Linux |
| Shared interface resources | Done: theme, icons and Home come from nodalia-design |
| Installable packages | From 0.1.0: AppImage, .deb, .rpm, .tar.gz, DMG, MSI and portable zip |

## App icon

Nodalia app icons are drawings of historical figures, each suite with its own treatment.
Pliego's is Benjamin Franklin, printer, publisher and author. Provenance and licence are in [`assets/app-icon/`](assets/app-icon/).

## The Nodalia suite

Pliego is one of the applications of [Nodalia](https://getnodalia.com), an independent software
project developed in public by [Daniel Miguel Tejedor](https://danielmigueltejedor.com).

## License

`MIT OR Apache-2.0`. See [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE) and
[`NOTICE`](NOTICE).
