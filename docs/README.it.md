<p align="center">
  <a href="../README.md"><img src="flags/fr.svg" width="18" height="12" alt="FR"> Français</a> ·
  <a href="README.en.md"><img src="flags/gb.svg" width="18" height="12" alt="EN"> English</a> ·
  <a href="README.es.md"><img src="flags/es.svg" width="18" height="12" alt="ES"> Español</a> ·
  <a href="README.de.md"><img src="flags/de.svg" width="18" height="12" alt="DE"> Deutsch</a> ·
  <strong><img src="flags/it.svg" width="18" height="12" alt="IT"> Italiano</strong>
</p>

# Photo Resizer & Renamer

**Ridimensiona, comprimi e rinomina foto e video al 100% offline — usando l'ora locale esatta del luogo di scatto, mai il fuso orario del PC.**

[![Latest Release](https://img.shields.io/github/v/release/furcy75/Photo-Resizer-Renamer?sort=semver)](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest)
[![Total Downloads](https://img.shields.io/github/downloads/furcy75/Photo-Resizer-Renamer/total)](https://github.com/furcy75/Photo-Resizer-Renamer/releases)
[![License: MIT](https://img.shields.io/github/license/furcy75/Photo-Resizer-Renamer)](../LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/furcy75/Photo-Resizer-Renamer/ci.yml?branch=main)](https://github.com/furcy75/Photo-Resizer-Renamer/actions)
[![Sponsor](https://img.shields.io/badge/Sponsor-%E2%99%A5-db2777?logo=githubsponsors)](https://github.com/sponsors/furcy75)

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="screenshot-dark.jpg">
    <source media="(prefers-color-scheme: light)" srcset="screenshot-light.jpg">
    <img alt="Anteprima di Photo Resizer & Renamer" src="screenshot-dark.jpg" width="100%">
  </picture>
</p>

<details>
<summary>Mostra entrambi i temi (Scuro e Chiaro)</summary>

| Tema scuro | Tema chiaro |
| :---: | :---: |
| ![Tema scuro](screenshot-dark.jpg) | ![Tema chiaro](screenshot-light.jpg) |

</details>

---

## Funzionalità principali

- **Ora locale esatta (`WallClock`)**: una foto scattata a Tokyo alle `18:42:05` resta `18:42:05` anche su un PC impostato su `Europe/Rome`. Deduce automaticamente il fuso dei video MP4 `mvhd` per prossimità (± 24 h).
- **4 formati di rinomina**: `IMG_YYYYMMDD_HHMMSS`, **Pixel** (`PXL_YYYYMMDD_HHMMSSmmm` con millisecondi EXIF), `YYYYMMDD_HHMMSS` e `YYYY_MM_DD_HH_MM_SS`.
- **Fonte data configurabile**: Automatico (EXIF / QuickTime / MP4 `mvhd`), Data del file (`mtime`) o Data estratta dal nome del file (WhatsApp, Pixel…).
- **Ridimensionamento e compressione SIMD (Lanczos3)**: lato max, percentuale, riquadro L × A, blocco ingrandimento, formato WebP / JPEG / PNG, orientamento EXIF (1–8), protezione GIF/WebP animati e conservazione `mtime`.
- **Anteprima dal vivo**: colonne ridimensionabili e ordinabili, larghezza automatica su **Percorso finale**, icone Foto/Video, casella per singolo file e pulsanti rapidi di esclusione.
- **5 lingue integrate** (<img src="flags/fr.svg" width="18" height="12" alt="FR"> <img src="flags/gb.svg" width="18" height="12" alt="EN"> <img src="flags/es.svg" width="18" height="12" alt="ES"> <img src="flags/de.svg" width="18" height="12" alt="DE"> <img src="flags/it.svg" width="18" height="12" alt="IT">), tema chiaro/scuro e **aggiornamenti verificati tramite SHA-256** con un clic.

---

## Download

| Piattaforma | Pacchetto | Utilizzo |
| :--- | :--- | :--- |
| **Windows 11** | `photo-resizer-renamer-setup-x64.exe` | Installer classico con collegamenti e aggiornamento diretto |
| **Windows 11** | `photo-resizer-renamer-windows-x64.zip` | **Portatile**: estrai su chiavetta USB o cartella locale senza installare |
| **Linux (x64)** | `photo-resizer-renamer-x86_64.AppImage` | **Autonomo e portatile**: `chmod +x` e avvio diretto |
| **Linux (x64)** | `photo-resizer-renamer-linux-x64.tar.gz` | Archivio portatile leggero senza AppImage |

Scarica sempre l'ultima versione con `SHA256SUMS.txt` da [GitHub Releases](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest).

---

## Sicurezza e verifica SHA-256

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

## Compilazione e supporto

```bash
git clone https://github.com/furcy75/Photo-Resizer-Renamer.git
cd photo-resizer-renamer
cargo test && cargo run --release
```

Supporta il progetto su [GitHub Sponsors](https://github.com/sponsors/furcy75). Licenza [MIT](../LICENSE).
