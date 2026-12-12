# Contribuer à Photo Resizer & Renamer

Merci pour votre intérêt !

## Règles techniques clés

1. **Zéro dépendance au fuseau horaire du PC** : n'appelez jamais le fuseau local système (`TimeZone::system()`, `Local::now()`, etc.) pour calculer un nom de fichier. Toute date cible est un `WallClock`.
2. **Traitement 100 % hors ligne** : aucune requête réseau en dehors de la vérification manuelle / opt-in des mises à jour.
3. **Écriture sûre** : toute opération disque passe par un fichier temporaire dans le même dossier puis remplacement atomique, avec gestion explicite des échanges croisés (`A -> B` et `B -> A`).
4. **Tests obligatoires** : toute modification de `wall_clock`, `rename_preview` ou du pipeline image doit être accompagnée de tests unitaires passant sous Windows et Linux.

## Lancer les vérifications localement

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```
