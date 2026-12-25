app-title = Photo Resizer & Renamer

btn-add-files = Ajouter fichiers
btn-add-folder = Ajouter dossier
btn-clear = Vider
btn-sponsor = Soutenir
btn-check-updates = Mises à jour
btn-install-update = Mettre à jour
btn-open-release = Ouvrir la release
btn-run-apply = Valider et lancer
btn-cancel = Annuler
btn-choose-output = Dossier de sortie…

section-operations = Opérations à appliquer
op-active = ACTIVÉ
op-inactive = DÉSACTIVÉ

section-presets = Renommage
preset-camera-img = IMG_YYYYMMDD_HHMMSS (heure locale)
preset-pixel-pxl = PXL_YYYYMMDD_HHMMSSmmm (UTC)
preset-pixel-compact = YYYYMMDD_HHMMSSmmm (UTC)
pixel-utc-note = Ce format utilise l'heure UTC.
preset-compact = YYYYMMDD_HHMMSS (heure locale)
preset-compact-utc = YYYYMMDD_HHMMSS (UTC)
preset-compact-ms = YYYYMMDD_HHMMSSmmm (heure locale)
preset-readable = YYYY_MM_DD_HH_MM_SS (heure locale)
preset-readable-utc = YYYY_MM_DD_HH_MM_SS (UTC)

label-date-source = Source de date
date-source-auto = Automatique (EXIF / vidéo)
date-source-file = Date du fichier (mtime)
date-source-filename = Date depuis le nom du fichier

section-resize = Redimensionnement & Compression
resize-max-side = Côté max (px)
resize-percentage = Pourcentage (%)
resize-fit-box = Boîte L × H (px)
label-no-upscale = Ne pas agrandir
label-format = Format
format-original = Identique
label-quality = Qualité JPEG
label-preserve-mtime = Conserver la date du fichier (mtime)
label-keep-if-larger = Garder l'original si plus léger

section-destination = Destination
dest-in-place = Sur place (écrasement)
dest-folder = Dossier de sortie séparé

toggle-manual-time = Édition manuelle de l'heure / fuseau
label-travel-tz = Fuseau du voyage
label-mvhd-local = Vidéos MP4/MOV déjà en heure locale
label-photo-shift = Décalage photos sans offset (± h)
label-video-shift = Décalage vidéos (± h)


filter-all = Tout cocher
filter-none = Tout décocher
filter-excl-videos = Exclure vidéos
filter-excl-photos = Exclure photos
filter-excl-collisions = Exclure collisions
filter-excl-unchanged = Exclure inchangés
filter-excl-mtime = Exclure mtime

drop-hint = Glissez-déposez vos photos, vidéos ou dossiers ici, ou cliquez sur « Ajouter fichiers / dossier ».
col-type = Type
col-current = Nom actuel
col-target = Chemin final
col-source = Source
col-offset = Offset
col-status = Statut

status-rename = À traiter
status-unchanged = Inchangé
status-collision = Collision
status-skipped = Ignoré
status-excluded = Exclu

update-checking = Vérification sur GitHub Releases…
update-up-to-date = À jour (v{ $version }).
update-available = Nouvelle version v{ $version } disponible (actuelle : v{ $current }).
update-downloading = Téléchargement et vérification SHA-256…
update-ready = Mise à jour vérifiée (SHA-256 OK). Redémarrage requis.
update-error = Échec : { $error }

summary-counts = { $selected }/{ $total } sélectionnés · { $renames } à traiter · { $collisions } collisions · { $unchanged } inchangés
open-photo = Cliquer pour ouvrir la photo
open-video = Cliquer pour ouvrir la vidéo
date-source-exif-orig = EXIF — Prise de vue (DateTimeOriginal)
date-source-exif-dig = EXIF — Numérisation (DateTimeDigitized)
date-source-exif-mod = EXIF — Modification (DateTime)
date-source-qt = Vidéo — QuickTime (creationdate)
date-source-mvhd = Vidéo — MP4/MOV (mvhd)
date-source-created = Date de création du fichier (ctime)
label-date-fallback = Repli automatique si le champ est absent
label-preserve-metadata = Conserver les métadonnées (EXIF / ICC)
resize-none = Aucun (conversion seule)
label-convert-heic-jpg = Convertir les HEIC/HEIF en JPG (tags EXIF conservés)
section-convert = Conversion
label-convert-png-jpg = Convertir les PNG en JPG
