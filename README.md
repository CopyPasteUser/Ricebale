<div align="center">

<img src="assets/icons/ricebale-128.png" alt="RiceBale application icon" width="88">

# RiceBale

**A small Rust archive manager with three desktop personalities.**

A lightweight Linux archive manager (Rust + egui) for ZIP, TAR, TAR.GZ and 7z archives
that follows the rice of [RiceBowl](https://github.com/CopyPasteUser/Ricebowl).
Part of the Riceware suite, next to [RiceField](https://github.com/CopyPasteUser/Ricefield),
[Taskotto](https://github.com/CopyPasteUser/Taskotto),
[Ricepaper](https://github.com/CopyPasteUser/Ricepaper),
[RiceView](https://github.com/CopyPasteUser/Riceview) and
[RiceCalc](https://github.com/CopyPasteUser/Ricecalc).

[Features](#features) - [Skins](#skins) - [Shortcuts](#shortcuts) - [Install](#install) - [Configuration](#configuration)

**Linux** - **X11 and Wayland** - **MIT licensed**

</div>

| Windows 10 | XP Luna | macOS |
| :---: | :---: | :---: |
| [![Windows 10 skin](docs/screenshots/windows10.png)](docs/screenshots/windows10.png) | [![XP Luna skin](docs/screenshots/luna.png)](docs/screenshots/luna.png) | [![macOS skin](docs/screenshots/macos.png)](docs/screenshots/macos.png) |

Every picture is an unedited capture of the running app.

## Features

- **Formats:** pure-Rust open, inspect, extract and create for `.zip`, `.tar`, `.tar.gz`/`.tgz`
  and `.7z` archives.
- **Zip-slip protection:** every extracted entry path is validated to reject `..`, absolute paths,
  Windows prefixes and NUL bytes.
- **Browse & filter:** navigate folders inside archives with breadcrumb/Up controls and filter
  entries live.
- **Extract & create:** extract all entries or only the selected entry/folder; create new
  archives from files or directories in any supported format.
- **Live dark mode:** follows the desktop's XDG Portal `org.freedesktop.appearance color-scheme`
  via `gdbus monitor` (`PR_SET_PDEATHSIG` + killed on drop), with `gsettings` and `GTK_THEME`
  fallbacks; explicit Light/Dark wins. Luna stays light, like Windows XP.
- **English & German UI:** follows `LC_ALL` / `LC_MESSAGES` / `LANG` or manual choice; German uses
  formal "Sie", decimal comma `,` and `Strg` / `Umschalt` / `Entf` shortcut labels. A unit test
  enforces that every UI string has a German translation.
- **Accessibility & Identity:** AccessKit names on all buttons; original blue Riceware zipper icon
  (`assets/icons/`, SVG + small SVG + 16–256 px PNGs); Wayland app id `ricebale` matching
  `ricebale.desktop`.
- **Fast startup:** fonts and the initial portal check run off the first frame (~84 ms median on
  live Wayland in release mode).

## Shortcuts

Labels show `Ctrl` (German UI shows `Strg` / `Umschalt` / `Entf`).

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+O` | Open archive |
| `Ctrl+E` | Extract all |
| `Ctrl+N` | New archive |
| `Backspace` | Go up one folder inside the archive |
| `F1` | Keyboard shortcuts |
| `Ctrl+Q` | Quit |

## Skins

- **Windows 10**: flat top toolbar, breadcrumb bar, clean table and status bar. Complete light
  and dark palettes.
- **Luna**: XP-style beige menu bar (`File` / `View` / `Help`), toolbar, sunken white table and
  status bar. Stays light, like XP.
- **Mac (Meridian)**: unified rounded top toolbar, left archive summary sidebar with format pill
  and compression ratio bar, clean list. Complete light and dark palettes.
- **System**: follows the active RiceBowl rice live: explicit `RICEBOWL_RICE` / `RICEBOWL_THEME`,
  then `base_theme` from `RICEBOWL_RICEFIELD_THEME_FILE`, then `RICEBOWL_DE_RECIPE`, falling back
  to Windows 10.

### What is approximate

The skins are original drawings that imitate the layout and colours of their models. They do not
use any Microsoft or Apple assets, fonts or logos, and they are not pixel-exact copies.
Window title bars and window buttons come from the compositor (the rice), not from RiceBale.
Dialogs (open, extract, create) are drawn by RiceBale in the active skin's colours rather than
using an XDG portal file chooser. Password-protected archives, RAR and split multi-volume archives
are not supported in v1. TAR archives do not carry per-entry compressed sizes.

## Install

Needs a current [Rust toolchain](https://rustup.rs/) and an X11 or Wayland session.

```bash
git clone https://github.com/CopyPasteUser/Ricebale.git
cd Ricebale
./install.sh     # cargo install to ~/.cargo/bin, desktop entry and icons in ~/.local/share
ricebale [archive]
```

Develop with `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`.

## Configuration

Settings live in `~/.config/ricebale/config.toml` (skin, language, appearance, recent files).
Environment overrides: `RICEBOWL_RICE=<windows10|luna|macos>` selects a skin;
`RICEBOWL_COLOR_SCHEME=prefer-dark` requests dark mode while Appearance is set to Automatic.

## Dependencies

No GTK dependency is pulled in.

- `eframe` / `egui` 0.33 (`glow`, `x11`, `wayland`, `accesskit`) — matches Ricepaper/RiceView/RiceCalc.
- `zip` 2 (`deflate`, `default-features = false`) — ZIP read/write.
- `tar` 0.4 + `flate2` 1 — TAR and TAR.GZ read/write.
- `sevenz-rust` 0.6 — pure-Rust 7z read/write.
- `libc` 0.2 — `PR_SET_PDEATHSIG` for the `gdbus monitor` child in `system_scheme.rs`.
- `serde` / `toml` — configuration persistence.

## License

RiceBale is independent of Microsoft and Apple. All bundled graphics are original.
MIT licensed.
