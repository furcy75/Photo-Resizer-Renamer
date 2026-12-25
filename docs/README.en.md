<p align="center">
  <a href="../README.md"><img src="flags/fr.svg" width="18" height="12" alt="FR"> Français</a> ·
  <strong><img src="flags/gb.svg" width="18" height="12" alt="EN"> English</strong> ·
  <a href="README.es.md"><img src="flags/es.svg" width="18" height="12" alt="ES"> Español</a> ·
  <a href="README.de.md"><img src="flags/de.svg" width="18" height="12" alt="DE"> Deutsch</a> ·
  <a href="README.it.md"><img src="flags/it.svg" width="18" height="12" alt="IT"> Italiano</a>
</p>

# Photo Resizer & Renamer

**Resize, compress, and rename your photos and videos 100% offline — using the exact capture-location local time, never your PC's timezone.**

[![Latest Release](https://img.shields.io/github/v/release/furcy75/Photo-Resizer-Renamer?sort=semver)](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest)
[![Total Downloads](https://img.shields.io/github/downloads/furcy75/Photo-Resizer-Renamer/total)](https://github.com/furcy75/Photo-Resizer-Renamer/releases)
[![License: MIT](https://img.shields.io/github/license/furcy75/Photo-Resizer-Renamer)](../LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/furcy75/Photo-Resizer-Renamer/ci.yml?branch=main)](https://github.com/furcy75/Photo-Resizer-Renamer/actions)
[![Sponsor](https://img.shields.io/badge/Sponsor-%E2%99%A5-db2777?logo=githubsponsors)](https://github.com/sponsors/furcy75)

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="screenshot-dark.jpg">
    <source media="(prefers-color-scheme: light)" srcset="screenshot-light.jpg">
    <img alt="Photo Resizer & Renamer preview" src="screenshot-light.jpg" width="100%">
  </picture>
</p>

<details>
<summary>View both themes (Dark & Light)</summary>

| Dark theme | Light theme |
| :---: | :---: |
| ![Dark theme](screenshot-dark.jpg) | ![Light theme](screenshot-light.jpg) |

</details>

---

## Highlights

- **Exact capture-location time (`WallClock`)**: a photo taken in Tokyo at `18:42:05` stays `18:42:05` even on a PC set to `Europe/Paris`. Automatically infers timezone offsets for UTC-only MP4 `mvhd` videos via proximity (±24h).
- **4 renaming formats**: `IMG_YYYYMMDD_HHMMSS`, **Pixel** (`PXL_YYYYMMDD_HHMMSSmmm` with EXIF milliseconds), `YYYYMMDD_HHMMSS`, and `YYYY_MM_DD_HH_MM_SS`.
- **Flexible date sources**: Automatic (EXIF / QuickTime / MP4 `mvhd`), File date (`mtime`), or Date extracted from the filename (WhatsApp, Pixel…).
- **Fast SIMD resizing & compression (Lanczos3)**: max side, percentage, fit box W × H, no-upscale guard, WebP / JPEG / PNG output, EXIF orientation (1–8) baked into pixels, animated GIF/WebP protection, and `mtime` preservation.
- **Live preview table**: resizable & sortable columns, auto-sized **Final path**, Photo/Video vector icons, per-file checkboxes, and quick-exclude buttons (*Exclude videos*, *collisions*, *unchanged*, *mtime*).
- **5 built-in languages** (<img src="flags/fr.svg" width="18" height="12" alt="FR"> <img src="flags/gb.svg" width="18" height="12" alt="EN"> <img src="flags/es.svg" width="18" height="12" alt="ES"> <img src="flags/de.svg" width="18" height="12" alt="DE"> <img src="flags/it.svg" width="18" height="12" alt="IT">) with instant switching, dark/light theme, and **SHA-256 verified one-click updates**.

---

## Download

Choose the package for your system (x64, zero runtime required):

| Platform | Package | Use case |
| :--- | :--- | :--- |
| **Windows 11** | `photo-resizer-renamer-setup-x64.exe` | Standard installer with shortcuts and direct updates |
| **Windows 11** | `photo-resizer-renamer-windows-x64.zip` | **Portable**: unzip onto a USB drive or local folder, no install |
| **Linux (x64)** | `photo-resizer-renamer-x86_64.AppImage` | **Standalone & portable**: `chmod +x` and run directly |
| **Linux (x64)** | `photo-resizer-renamer-linux-x64.tar.gz` | Lightweight portable archive without AppImage wrapper |

> Always download the latest release and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest).

---

## Before / After Examples

### 1. Tokyo trip processed on a PC set to `Europe/Paris`

| Original file | Metadata read | Default (`IMG_`) | Pixel mode (`PXL_`) |
| :--- | :--- | :--- | :--- |
| `DSC04120.JPG` | EXIF `2026:07:14 18:42:05.412` (`+09:00`) | `IMG_20260714_184205.jpg` | `PXL_20260714_184205412.jpg` |
| `C0012.MP4` | MP4 `mvhd` `2026-07-14T09:42:12Z` → `+09:00` inferred | `IMG_20260714_184212.mp4` | `PXL_20260714_184212000.mp4` |

### 2. Burst shots within the same second

Suffixes `_1`, `_2` are only added on real collisions (highlighted in red in the live preview):

| Original file | EXIF | Result |
| :--- | :--- | :--- |
| `DSC04121.JPG` | `2026:07:14 18:45:00` | `IMG_20260714_184500.jpg` |
| `DSC04122.JPG` | `2026:07:14 18:45:00` | `IMG_20260714_184500_1.jpg` |

---

## Scope & Explicit Exclusions

| Format / Case | Behavior |
| :--- | :--- |
| **JPEG, PNG, WebP, BMP, TIFF, static GIF** | Resize, compress, EXIF orientation (1–8), rename |
| **Animated GIF / WebP** | **Rename only** — never silently flattened |
| **MP4, MOV, MKV, AVI, WebM** | **Rename only** — never re-encoded |
| **PDF** | **Excluded** — use [ExifCleaner](https://github.com/szTheory/exifcleaner) |
| **SVG** | **Skipped** |
| **Camera RAW** (CR3, NEF, ARW, DNG…) | **Out of v1 scope** |

---

## Portable Mode (USB Drive)

Create an empty `portable.mode` file (or a `config/` folder) next to the binary: all settings and logs stay local in that folder.

---

## Security & SHA-256 Verification

Windows binaries are not signed with a paid EV/OV certificate in v1, so Windows SmartScreen may show a warning. Source code is 100% public, built by GitHub Actions, and every release publishes `SHA256SUMS.txt`.

**Windows (PowerShell):**

```powershell
Get-FileHash .\photo-resizer-renamer-windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

**Linux (bash):**

```bash
sha256sum -c SHA256SUMS.txt --ignore-missing
```

---

## Build, Contribute & Sponsor

```bash
git clone https://github.com/furcy75/Photo-Resizer-Renamer.git
cd photo-resizer-renamer
cargo test && cargo run --release
```

See [CONTRIBUTING.md](../CONTRIBUTING.md) and [SECURITY.md](../SECURITY.md).  
If this tool saves you time, you can [support the project on GitHub Sponsors](https://github.com/sponsors/furcy75).

Licensed under the [MIT License](../LICENSE).
