# SpaceFinder

*[English version](README.EN.md)*

Analyseur d'espace disque rapide et léger pour Linux, inspiré de **SpaceMonger 1.4**, écrit en **Rust** avec **egui/eframe**.

## Fonctionnalités

- **Treemap *squarified* imbriqué** avec en-têtes de dossiers, bloc *Espace libre* hachuré et carte HUD flottante au survol.
- **Scanner POSIX parallèle** (`rayon`) avec déduplication des liens physiques (*hard links*), respect des frontières de systèmes de fichiers (`--one-file-system`), suivi de progression et annulation instantanée.
- **Navigation fluide** : double-clic / `Entrée` pour zoomer, `Backspace` / bouton Précédent pour remonter, `Home` pour la racine, fil d'Ariane cliquable, rescan partiel d'un sous-dossier (`F5`).
- **Interface moderne** : thème **Sombre / Clair**, coloration par **Profondeur**, **Type de fichier** ou **Âge (`mtime`)**, bascule **Disque alloué (`st_blocks`) / Taille apparente (`st_size`)**, recherche temps réel (`Ctrl+F`) et panneau latéral avec barres proportionnelles.
- **Intégration bureau Linux** : corbeille XDG (FreeDesktop Trash), suppression définitive sécurisée, ouverture dans le gestionnaire de fichiers (D-Bus `FileManager1` / `xdg-open`), ouverture de terminal et détection des volumes montés (`/proc/mounts`).

## Compilation

```bash
cargo build --release -p spacefinder-ui
./target/release/spacefinder
```

## Packaging (Debian, Arch/Manjaro, Fedora, `.tar.gz`)

```bash
./packaging/build-packages.sh
```

Les paquets `.deb`, `.pkg.tar.zst`, `.rpm` et `.tar.gz` sont générés dans `dist/`.

## Licence

MIT — voir [LICENSE](LICENSE).
