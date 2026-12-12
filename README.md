# Photo Resizer & Renamer

**Redimensionnez, compressez et renommez vos photos et vidéos 100 % hors ligne — à l'heure exacte du lieu de prise de vue, jamais à celle de votre PC.**

[![Latest Release](https://img.shields.io/github/v/release/furcy75/photo-resizer-renamer?sort=semver)](https://github.com/furcy75/photo-resizer-renamer/releases/latest)
[![Total Downloads](https://img.shields.io/github/downloads/furcy75/photo-resizer-renamer/total)](https://github.com/furcy75/photo-resizer-renamer/releases)
[![License: MIT](https://img.shields.io/github/license/furcy75/photo-resizer-renamer)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/furcy75/photo-resizer-renamer/ci.yml?branch=main)](https://github.com/furcy75/photo-resizer-renamer/actions)
[![Sponsor](https://img.shields.io/badge/Sponsor-%E2%99%A5-db2777?logo=githubsponsors)](https://github.com/sponsors/furcy75)

<!-- Remplacer par le GIF (< 15 s, lisible en clair et sombre) dès la première capture UI -->
![Démo : glisser-déposer, aperçu live avec collision en rouge, bascule IMG_ et exécution](docs/demo.gif)

---

## Téléchargement

Choisissez le format adapté à votre machine (x64, aucun runtime à installer) :

| Plateforme | Livrable | Cas d'usage |
| :--- | :--- | :--- |
| **Windows 11** | `photo-resizer-renamer-setup-x64.exe` | Installation classique avec raccourcis et mise à jour directe |
| **Windows 11** | `photo-resizer-renamer-windows-x64.zip` | **Portable** : dézippez sur une clé USB ou un dossier local, sans installation |
| **Linux (x64)** | `photo-resizer-renamer-x86_64.AppImage` | **Autonome et portable** : rendez exécutable (`chmod +x`) et lancez directement |
| **Linux (x64)** | `photo-resizer-renamer-linux-x64.tar.gz` | Archive portable légère sans surcouche AppImage |

> Téléchargez toujours la dernière version ainsi que le fichier `SHA256SUMS.txt` depuis la page [GitHub Releases](https://github.com/furcy75/photo-resizer-renamer/releases/latest).

---

## Exemples concrets (avant / après)

### 1. Voyage à Tokyo traité sur un PC réglé sur `Europe/Paris`

Un nom de fichier représente l'**heure locale sur place** (`WallClock`), jamais le fuseau de l'ordinateur.  
L'application lit `OffsetTimeOriginal` (`+09:00`) sur la photo et déduit automatiquement le fuseau de la vidéo MP4 `mvhd` (stockée en UTC) par proximité temporelle (± 24 h) :

| Fichier d'origine | Métadonnée lue | Résultat (défaut `IMG_`) | Résultat (sans `IMG_`) |
| :--- | :--- | :--- | :--- |
| `DSC04120.JPG` | EXIF `2026:07:14 18:42:05` (`+09:00`) | `IMG_20260714_184205.jpg` | `20260714_184205.jpg` |
| `C0012.MP4` | MP4 `mvhd` `2026-07-14T09:42:12Z` → `+09:00` déduit | `IMG_20260714_184212.mp4` | `20260714_184212.mp4` |

Photo et vidéo s'intercalent dans l'ordre chronologique réel, sans préfixe `VID_` séparé.

### 2. Rafale dans la même seconde (résolution de collision)

Pas de `_001` inutile sur les photos uniques. Un suffixe `_1`, `_2` n'apparaît qu'en cas de collision réelle (affichée en rouge dans l'aperçu avant exécution) :

| Fichier d'origine | EXIF | Résultat |
| :--- | :--- | :--- |
| `DSC04121.JPG` | `2026:07:14 18:45:00` | `IMG_20260714_184500.jpg` |
| `DSC04122.JPG` | `2026:07:14 18:45:00` | `IMG_20260714_184500_1.jpg` |
| `DSC04123.JPG` | `2026:07:14 18:45:00` | `IMG_20260714_184500_2.jpg` |

### 3. Fichier sans EXIF (capture d'écran, MKV, WebM…)

Quand aucune date interne valide n'existe (ou que l'EXIF vaut `0000:00:00 00:00:00`), l'outil se replie proprement sur `mtime` avec le **Fuseau du voyage** choisi (jamais le fuseau du PC) et affiche un badge `mtime` dans l'aperçu :

| Fichier d'origine | Source de date | Fuseau du voyage | Résultat |
| :--- | :--- | :--- | :--- |
| `Screenshot_01.png` | `mtime` (`2026-07-14T10:00:00Z`) | `Asia/Tokyo` (`+09:00`) | `IMG_20260714_190000.png` |

---

## Ce que l'outil fait — et refuse de faire

| Format / Cas | Comportement |
| :--- | :--- |
| **JPEG, PNG, WebP, BMP, TIFF, GIF (statiques)** | Redimensionnement, compression, correction d'orientation EXIF (1–8), renommage |
| **GIF / WebP animés** | **Renommage seul** — ignorés en redimensionnement pour ne jamais les aplatir silencieusement |
| **MP4, MOV, MKV, AVI, WebM** | **Renommage seul** — aucun réencodage, aucune perte de qualité vidéo |
| **HEIC/HEIF & AVIF** | Prévus en v1.1 via *feature flags* Cargo après validation du packaging autonome |
| **PDF** | **Refusé** — utilisez [ExifCleaner](https://github.com/szTheory/exifcleaner) pour nettoyer vos PDF |
| **SVG** | **Ignoré** (avec motif affiché dans le journal) |
| **RAW appareil photo** (CR3, NEF, ARW, DNG…) | **Hors périmètre v1** |

> **Limite Linux (AppImage) :** un AppImage embarque les bibliothèques applicatives, mais s'appuie toujours sur la `glibc` du système, X11/Wayland et les pilotes GPU. En cas de souci graphique, un repli en rendu logiciel est prévu.

---

## Mode portable (clé USB)

Créez simplement un fichier vide `portable.mode` (ou un dossier `config/`) à côté de l'exécutable :

```text
photo-resizer-renamer.exe
portable.mode
```

Tous les réglages et journaux restent alors dans ce dossier au lieu d'utiliser `%APPDATA%` ou `$XDG_CONFIG_HOME`.

---

## Sécurité et vérification SHA-256

### Pourquoi Windows SmartScreen peut afficher un avertissement ?

En v1, les binaires Windows ne sont pas signés avec un certificat payant EV/OV. Windows SmartScreen affiche donc un écran bleu « Windows a protégé votre ordinateur » jusqu'à ce que le binaire acquière de la réputation.  
Le code source est intégralement public, les binaires sont compilés par GitHub Actions, et chaque release publie un fichier `SHA256SUMS.txt`.

### Vérifier l'intégrité du fichier téléchargé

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

## Contribuer

### Compilation locale en 3 commandes

Prérequis : [Rust](https://rustup.rs/) (édition 2024, `rustc >= 1.85`).

```bash
git clone https://github.com/furcy75/photo-resizer-renamer.git
cd photo-resizer-renamer
cargo test && cargo run --release
```

### Ajouter une langue

L'interface utilise [Fluent](https://projectfluent.org/) (`.ftl`) embarqué à la compilation (`locales/fr.ftl`, `en.ftl`, `es.ftl`, `de.ftl`, `it.ftl`).  
Pour ajouter une traduction, copiez `locales/en.ftl`, traduisez les clés et vérifiez qu'aucune clé ne manque via les tests CI.

Consultez [CONTRIBUTING.md](CONTRIBUTING.md) pour le flux de PR et [SECURITY.md](SECURITY.md) pour signaler une faille.

---

## Licence

Distribué sous licence [MIT](LICENSE).
