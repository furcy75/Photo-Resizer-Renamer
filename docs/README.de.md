<p align="center">
  <a href="../README.md"><img src="flags/fr.svg" width="18" height="12" alt="FR"> Français</a> ·
  <a href="README.en.md"><img src="flags/gb.svg" width="18" height="12" alt="EN"> English</a> ·
  <a href="README.es.md"><img src="flags/es.svg" width="18" height="12" alt="ES"> Español</a> ·
  <strong><img src="flags/de.svg" width="18" height="12" alt="DE"> Deutsch</strong> ·
  <a href="README.it.md"><img src="flags/it.svg" width="18" height="12" alt="IT"> Italiano</a>
</p>

# Photo Resizer & Renamer

**Verkleinern, komprimieren und benennen Sie Fotos & Videos 100 % offline um — immer nach der exakten Ortszeit am Aufnahmeort, niemals nach der Zeitzone Ihres PCs.**

[![Latest Release](https://img.shields.io/github/v/release/furcy75/Photo-Resizer-Renamer?sort=semver)](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest)
[![Total Downloads](https://img.shields.io/github/downloads/furcy75/Photo-Resizer-Renamer/total)](https://github.com/furcy75/Photo-Resizer-Renamer/releases)
[![License: MIT](https://img.shields.io/github/license/furcy75/Photo-Resizer-Renamer)](../LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/furcy75/Photo-Resizer-Renamer/ci.yml?branch=main)](https://github.com/furcy75/Photo-Resizer-Renamer/actions)
[![Sponsor](https://img.shields.io/badge/Sponsor-%E2%99%A5-db2777?logo=githubsponsors)](https://github.com/sponsors/furcy75)

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="screenshot-dark.jpg">
    <source media="(prefers-color-scheme: light)" srcset="screenshot-light.jpg">
    <img alt="Vorschau von Photo Resizer & Renamer" src="screenshot-dark.jpg" width="100%">
  </picture>
</p>

<details>
<summary>Beide Designs anzeigen (Dunkel & Hell)</summary>

| Dunkles Design | Helles Design |
| :---: | :---: |
| ![Dunkles Design](screenshot-dark.jpg) | ![Helles Design](screenshot-light.jpg) |

</details>

---

## Highlights

- **Exakte Ortszeit (`WallClock`)**: Ein in Tokio um `18:42:05` aufgenommenes Foto bleibt `18:42:05`, auch auf einem PC in `Europe/Berlin`. Automatische Zeitzonen-Ableitung für UTC-MP4-Videos (`mvhd`) über zeitliche Nähe (± 24 Std.).
- **4 Umbenennungsformate**: `IMG_YYYYMMDD_HHMMSS`, **Pixel** (`PXL_YYYYMMDD_HHMMSSmmm` mit EXIF-Millisekunden), `YYYYMMDD_HHMMSS` und `YYYY_MM_DD_HH_MM_SS`.
- **Wählbare Datumsquelle**: Automatisch (EXIF / QuickTime / MP4 `mvhd`), Dateidatum (`mtime`) oder Datum aus dem Dateinamen (WhatsApp, Pixel…).
- **Schnelle SIMD-Skalierung & Kompression (Lanczos3)**: Max. Seite, Prozent, Rahmen B × H, kein Vergrößern, WebP / JPEG / PNG, EXIF-Ausrichtung (1–8), Schutz animierter GIF/WebP und `mtime`-Erhalt.
- **Live-Vorschau**: größenveränderbare & sortierbare Spalten, automatische Breite für **Zielpfad**, Foto-/Video-Symbole, Auswahlkästchen pro Datei und Schnellausschluss-Buttons.
- **5 integrierte Sprachen** (<img src="flags/fr.svg" width="18" height="12" alt="FR"> <img src="flags/gb.svg" width="18" height="12" alt="EN"> <img src="flags/es.svg" width="18" height="12" alt="ES"> <img src="flags/de.svg" width="18" height="12" alt="DE"> <img src="flags/it.svg" width="18" height="12" alt="IT">), Hell-/Dunkelmodus und **SHA-256-verifizierte Updates** per Klick.

---

## Download

| Plattform | Paket | Einsatzzweck |
| :--- | :--- | :--- |
| **Windows 11** | `photo-resizer-renamer-setup-x64.exe` | Klassischer Installer mit Verknüpfungen und direktem Update |
| **Windows 11** | `photo-resizer-renamer-windows-x64.zip` | **Portabel**: auf USB-Stick oder Ordner entpacken, ohne Installation |
| **Linux (x64)** | `photo-resizer-renamer-x86_64.AppImage` | **Eigenständig & portabel**: `chmod +x` und direkt starten |
| **Linux (x64)** | `photo-resizer-renamer-linux-x64.tar.gz` | Schlankes portables Archiv ohne AppImage-Wrapper |

Laden Sie stets die neueste Version samt `SHA256SUMS.txt` über [GitHub Releases](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest).

---

## Sicherheit & SHA-256-Prüfung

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

## Selbst bauen & unterstützen

```bash
git clone https://github.com/furcy75/Photo-Resizer-Renamer.git
cd photo-resizer-renamer
cargo test && cargo run --release
```

Unterstützen Sie das Projekt über [GitHub Sponsors](https://github.com/sponsors/furcy75). Lizenz: [MIT](../LICENSE).
