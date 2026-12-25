<p align="center">
  <a href="../README.md"><img src="flags/fr.svg" width="18" height="12" alt="FR"> Français</a> ·
  <a href="README.en.md"><img src="flags/gb.svg" width="18" height="12" alt="EN"> English</a> ·
  <strong><img src="flags/es.svg" width="18" height="12" alt="ES"> Español</strong> ·
  <a href="README.de.md"><img src="flags/de.svg" width="18" height="12" alt="DE"> Deutsch</a> ·
  <a href="README.it.md"><img src="flags/it.svg" width="18" height="12" alt="IT"> Italiano</a>
</p>

# Photo Resizer & Renamer

**Redimensiona, comprime y renombra tus fotos y vídeos 100 % sin conexión — usando la hora local exacta del lugar de captura, nunca la zona horaria de tu PC.**

[![Latest Release](https://img.shields.io/github/v/release/furcy75/Photo-Resizer-Renamer?sort=semver)](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest)
[![Total Downloads](https://img.shields.io/github/downloads/furcy75/Photo-Resizer-Renamer/total)](https://github.com/furcy75/Photo-Resizer-Renamer/releases)
[![License: MIT](https://img.shields.io/github/license/furcy75/Photo-Resizer-Renamer)](../LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/furcy75/Photo-Resizer-Renamer/ci.yml?branch=main)](https://github.com/furcy75/Photo-Resizer-Renamer/actions)
[![Sponsor](https://img.shields.io/badge/Sponsor-%E2%99%A5-db2777?logo=githubsponsors)](https://github.com/sponsors/furcy75)

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="screenshot-dark.jpg">
    <source media="(prefers-color-scheme: light)" srcset="screenshot-light.jpg">
    <img alt="Vista previa de Photo Resizer & Renamer" src="screenshot-dark.jpg" width="100%">
  </picture>
</p>

<details>
<summary>Ver ambos temas (Oscuro y Claro)</summary>

| Tema oscuro | Tema claro |
| :---: | :---: |
| ![Tema oscuro](screenshot-dark.jpg) | ![Tema claro](screenshot-light.jpg) |

</details>

---

## Características principales

- **Hora local exacta (`WallClock`)**: una foto tomada en Tokio a las `18:42:05` mantiene `18:42:05` incluso en un PC configurado en `Europe/Madrid`. Deduce automáticamente el desfase de vídeos MP4 `mvhd` por proximidad (± 24 h).
- **4 formatos de renombrado**: `IMG_YYYYMMDD_HHMMSS`, **Pixel** (`PXL_YYYYMMDD_HHMMSSmmm` con milisegundos EXIF), `YYYYMMDD_HHMMSS` y `YYYY_MM_DD_HH_MM_SS`.
- **Fuente de fecha configurable**: Automático (EXIF / QuickTime / MP4 `mvhd`), Fecha del archivo (`mtime`) o Fecha extraída del nombre de archivo (WhatsApp, Pixel…).
- **Redimensionado y compresión SIMD (Lanczos3)**: lado máx., porcentaje, caja An × Al, protección contra ampliación, salida WebP / JPEG / PNG, corrección de orientación EXIF (1–8), protección de GIF/WebP animados y conservación de `mtime`.
- **Vista previa en directo**: columnas redimensionables y ordenables, ajuste automático de **Ruta final**, iconos de Foto/Vídeo, casilla por archivo y botones rápidos de exclusión.
- **5 idiomas integrados** (<img src="flags/fr.svg" width="18" height="12" alt="FR"> <img src="flags/gb.svg" width="18" height="12" alt="EN"> <img src="flags/es.svg" width="18" height="12" alt="ES"> <img src="flags/de.svg" width="18" height="12" alt="DE"> <img src="flags/it.svg" width="18" height="12" alt="IT">), tema claro/oscuro y **actualizaciones verificadas por SHA-256** en un clic.

---

## Descarga

| Plataforma | Archivo | Uso recomendado |
| :--- | :--- | :--- |
| **Windows 11** | `photo-resizer-renamer-setup-x64.exe` | Instalador clásico con accesos directos y actualización directa |
| **Windows 11** | `photo-resizer-renamer-windows-x64.zip` | **Portátil**: descomprime en un USB o carpeta local sin instalar |
| **Linux (x64)** | `photo-resizer-renamer-x86_64.AppImage` | **Autónomo y portátil**: `chmod +x` y ejecutar |
| **Linux (x64)** | `photo-resizer-renamer-linux-x64.tar.gz` | Archivo portátil ligero sin capa AppImage |

Descarga siempre la última versión junto con `SHA256SUMS.txt` desde [GitHub Releases](https://github.com/furcy75/Photo-Resizer-Renamer/releases/latest).

---

## Seguridad y verificación SHA-256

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

## Compilar y apoyar

```bash
git clone https://github.com/furcy75/Photo-Resizer-Renamer.git
cd photo-resizer-renamer
cargo test && cargo run --release
```

Apoya el proyecto en [GitHub Sponsors](https://github.com/sponsors/furcy75). Licencia [MIT](../LICENSE).
