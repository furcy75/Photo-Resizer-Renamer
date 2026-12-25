<p align="center">
  <strong><img src="docs/flags/fr.svg" width="18" height="12" alt="FR"> Français</strong> ·
  <a href="docs/README.en.md"><img src="docs/flags/gb.svg" width="18" height="12" alt="EN"> English</a> ·
  <a href="docs/README.es.md"><img src="docs/flags/es.svg" width="18" height="12" alt="ES"> Español</a> ·
  <a href="docs/README.de.md"><img src="docs/flags/de.svg" width="18" height="12" alt="DE"> Deutsch</a> ·
  <a href="docs/README.it.md"><img src="docs/flags/it.svg" width="18" height="12" alt="IT"> Italiano</a>
</p>

# Photo Resizer & Renamer

**Redimensionnez, compressez et renommez vos photos et vidéos 100 % hors ligne — à l'heure exacte du lieu de prise de vue, jamais à celle de votre PC.**

[![Latest Release](https://img.shields.io/github/v/release/furcy75/Photo-Resizer-Renamer?sort=semver)](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest)
[![Total Downloads](https://img.shields.io/github/downloads/furcy75/Photo-Resizer-Renamer/total)](https://github.com/furcy75/Photo-Resizer-Renamer/releases)
[![License: MIT](https://img.shields.io/github/license/furcy75/Photo-Resizer-Renamer)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/furcy75/Photo-Resizer-Renamer/ci.yml?branch=main)](https://github.com/furcy75/Photo-Resizer-Renamer/actions)
[![Sponsor](https://img.shields.io/badge/Sponsor-%E2%99%A5-db2777?logo=githubsponsors)](https://github.com/sponsors/furcy75)

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-dark.jpg">
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshot-light.jpg">
    <img alt="Aperçu de Photo Resizer & Renamer" src="docs/screenshot-dark.jpg" width="100%">
  </picture>
</p>

<details>
<summary>Voir les deux thèmes (Sombre & Clair)</summary>

| Thème sombre (Français) | Thème clair (English) |
| :---: | :---: |
| ![Thème sombre](docs/screenshot-dark.jpg) | ![Thème clair](docs/screenshot-light.jpg) |

</details>

---

## Points forts

- **Heure locale exacte (`WallClock`)** : une photo prise à Tokyo à `18:42:05` reste `18:42:05` même sur un PC en `Europe/Paris`. Déduction automatique du fuseau pour les vidéos MP4 `mvhd` par proximité (± 24 h).
- **4 formats de renommage** : `IMG_YYYYMMDD_HHMMSS`, **Pixel** (`PXL_YYYYMMDD_HHMMSSmmm` avec millisecondes EXIF), `YYYYMMDD_HHMMSS` et `YYYY_MM_DD_HH_MM_SS`.
- **Source de date au choix** : automatique (EXIF / QuickTime / MP4 `mvhd`), date du fichier (`mtime`) ou date extraite du nom de fichier (WhatsApp, Pixel…).
- **Redimensionnement & compression rapides (SIMD Lanczos3)** : côté max, pourcentage, boîte L × H, non-agrandissement, conversion WebP / JPEG / PNG, correction d'orientation EXIF (1–8), protection des GIF/WebP animés et conservation `mtime`.
- **Aperçu en direct ultra-clair** : colonnes redimensionnables et triables, autosize sur le **Chemin final**, icônes Photo / Vidéo, coche par fichier et boutons rapides d'exclusion (*Exclure vidéos*, *collisions*, *inchangés*, *mtime*).
- **5 langues intégrées** (<img src="docs/flags/fr.svg" width="18" height="12" alt="FR"> <img src="docs/flags/gb.svg" width="18" height="12" alt="EN"> <img src="docs/flags/es.svg" width="18" height="12" alt="ES"> <img src="docs/flags/de.svg" width="18" height="12" alt="DE"> <img src="docs/flags/it.svg" width="18" height="12" alt="IT">) avec bascule instantanée, thème clair/sombre et **mises à jour vérifiées par SHA-256** en un clic.

---

## Téléchargement

Choisissez le format adapté à votre machine (x64, aucun runtime à installer) :

| Plateforme | Livrable | Cas d'usage |
| :--- | :--- | :--- |
| **Windows 11** | `photo-resizer-renamer-setup-x64.exe` | Installation classique avec raccourcis et mise à jour directe |
| **Windows 11** | `photo-resizer-renamer-windows-x64.zip` | **Portable** : dézippez sur une clé USB ou un dossier local, sans installation |
| **Linux (x64)** | `photo-resizer-renamer-x86_64.AppImage` | **Autonome et portable** : `chmod +x` puis lancement direct |
| **Linux (x64)** | `photo-resizer-renamer-linux-x64.tar.gz` | Archive portable légère sans surcouche AppImage |

> Téléchargez toujours la dernière version ainsi que `SHA256SUMS.txt` depuis [GitHub Releases](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest).

---

## Exemples concrets (avant / après)

### 1. Voyage à Tokyo traité sur un PC réglé sur `Europe/Paris`

| Fichier d'origine | Métadonnée lue | Défaut (`IMG_`) | Mode Pixel (`PXL_`) |
| :--- | :--- | :--- | :--- |
| `DSC04120.JPG` | EXIF `2026:07:14 18:42:05.412` (`+09:00`) | `IMG_20260714_184205.jpg` | `PXL_20260714_184205412.jpg` |
| `C0012.MP4` | MP4 `mvhd` `2026-07-14T09:42:12Z` → `+09:00` déduit | `IMG_20260714_184212.mp4` | `PXL_20260714_184212000.mp4` |

### 2. Rafale dans la même seconde (collisions)

Un suffixe `_1`, `_2` n'apparaît qu'en cas de collision réelle (surlignée en rouge dans l'aperçu) :

| Fichier d'origine | EXIF | Résultat |
| :--- | :--- | :--- |
| `DSC04121.JPG` | `2026:07:14 18:45:00` | `IMG_20260714_184500.jpg` |
| `DSC04122.JPG` | `2026:07:14 18:45:00` | `IMG_20260714_184500_1.jpg` |

---

## Ce que l'outil fait — et refuse de faire

| Format / Cas | Comportement |
| :--- | :--- |
| **JPEG, PNG, WebP, BMP, TIFF, GIF (statiques)** | Redimensionnement, compression, correction d'orientation EXIF (1–8), renommage |
| **GIF / WebP animés** | **Renommage seul** — jamais aplatis silencieusement |
| **MP4, MOV, MKV, AVI, WebM** | **Renommage seul** — aucun réencodage, aucune perte de qualité |
| **PDF** | **Refusé** — utilisez [ExifCleaner](https://github.com/szTheory/exifcleaner) |
| **SVG** | **Ignoré** |
| **RAW appareil photo** (CR3, NEF, ARW, DNG…) | **Hors périmètre v1** |

---

## Mode portable (clé USB)

Créez un fichier vide `portable.mode` (ou un dossier `config/`) à côté de l'exécutable : tous les réglages et journaux restent alors dans ce dossier.

---

## Sécurité et vérification SHA-256

Les binaires Windows ne disposent pas de certificat payant EV/OV : Windows SmartScreen peut afficher un avertissement. Le code source est 100 % public, compilé par GitHub Actions, et chaque release publie `SHA256SUMS.txt`.

**Windows (PowerShell) :**

```powershell
Get-FileHash .\photo-resizer-renamer-windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

**Linux (bash) :**

```bash
sha256sum -c SHA256SUMS.txt --ignore-missing
```

---

## Contribuer & Soutenir

```bash
git clone https://github.com/furcy75/Photo-Resizer-Renamer.git
cd photo-resizer-renamer
cargo test && cargo run --release
```

Consultez [CONTRIBUTING.md](CONTRIBUTING.md) et [SECURITY.md](SECURITY.md).  
Si cet outil vous fait gagner du temps, vous pouvez [soutenir le projet sur GitHub Sponsors](https://github.com/sponsors/furcy75).

Distribué sous licence [MIT](LICENSE).
