# SpaceFinder

*[English version](README.EN.md)*

Analyseur d'espace disque rapide et léger pour Linux, inspiré de **SpaceMonger 1.4**, écrit en **Rust** avec **egui/eframe**.

## Fonctionnalités

- **Treemap *squarified* imbriqué** : affiche les dossiers avec des en-têtes encadrés et des tuiles proportionnelles, un bloc **Espace libre** hachuré optionnel, ainsi qu'une carte HUD flottante au survol indiquant la taille, le pourcentage, le nombre de fichiers et l'ancienneté.
- **Scanner Linux parallèle rapide** : parcours multi-threadé (`rayon`) avec déduplication des liens physiques (*hard links* via `(st_dev, st_ino)`), protection par frontière de système de fichiers (`--one-file-system` activé par défaut pour ignorer `/proc`, `/sys`, `/dev` et les montages réseau), progression en direct et annulation instantanée.
- **Interface moderne & modes visuels** :
  - **Thèmes Sombre et Clair** avec chargement des polices système natives de Linux (`fc-match`).
  - Coloration par **Profondeur** (style SpaceMonger 1.4), **Type de fichier** ou **Âge de modification (`mtime`)**.
  - Bascule entre **Espace disque alloué (`st_blocks`)** et **Taille apparente (`st_size`)**.
  - Filtre de recherche en temps réel (`Ctrl+F`), fil d'Ariane cliquable et panneau latéral rétractable avec barres proportionnelles.
- **Intégration bureau Linux** :
  - Suppression sécurisée vers la **corbeille XDG FreeDesktop** (et suppression définitive avec confirmation et protection des chemins système critiques).
  - Révélation dans le gestionnaire de fichiers via D-Bus (`org.freedesktop.FileManager1`) avec fallback `xdg-open`.
  - Ouverture d'un terminal dans le dossier, copie du chemin, rescan d'un sous-dossier et tableau de bord des volumes montés (`/proc/mounts`).
- **Binaire natif compact** : exécutable release d'environ 3,6 Mo avec un minimum de dépendances dynamiques (`libc`, `libm`, `libgcc_s`).

## Raccourcis clavier

| Raccourci | Action |
| :--- | :--- |
| `Ctrl+O` | Ouvrir le sélecteur de dossier |
| `Ctrl+F` | Rechercher / filtrer la vue courante |
| `Double-clic` / `Entrée` | Zoomer dans le dossier sélectionné |
| `Backspace` / `Alt+Haut` / Bouton Précédent | Remonter d'un niveau |
| `Home` | Revenir à la racine scannée |
| `F5` | Rescanner la vue courante |
| `Suppr` (`Delete`) | Mettre l'élément sélectionné à la corbeille |
| `Maj+Suppr` (`Shift+Delete`) | Supprimer définitivement (avec confirmation) |
| `Échap` (`Escape`) | Effacer la recherche / fermer la fenêtre |

## Compilation depuis les sources

Nécessite Rust (stable) et les bibliothèques bureau Linux standards (`fontconfig`, OpenGL/Wayland/X11).

```bash
git clone https://github.com/cmagnani/SpaceFinder.git
cd SpaceFinder
cargo build --release -p spacefinder-ui
./target/release/spacefinder
```

Vous pouvez aussi passer directement un dossier cible en argument :

```bash
./target/release/spacefinder ~
```

## Packaging (Debian, Arch/Manjaro, Fedora, `.tar.gz` portable)

```bash
./packaging/build-packages.sh
```

Les paquets suivants sont générés dans `dist/` :

- `spacefinder_<version>_amd64.deb` (Debian / Ubuntu)
- `spacefinder-<version>-1-x86_64.pkg.tar.zst` (Arch Linux / Manjaro)
- `spacefinder-<version>-1.fc41.x86_64.rpm` (Fedora / RHEL)
- `spacefinder-<version>-linux-x86_64.tar.gz` (Archive portable avec script d'installation utilisateur `install.sh`)

## Architecture du workspace

- `crates/spacefinder-core` : arbre de fichiers en arène contiguë, scanner POSIX parallèle, moteur de layout *squarified treemap* et tests unitaires.
- `crates/spacefinder-platform` : intégration bureau Linux (corbeille XDG, D-Bus `FileManager1`, lanceur de terminal, sélecteur de dossier `zenity`/`kdialog`, `/proc/mounts`).
- `crates/spacefinder-ui` : application desktop construite avec `egui`/`eframe`.
- `crates/spacefinder-cli` : utilitaire CLI léger pour le scan et le benchmark du moteur de layout.

## Licence

MIT — voir [LICENSE](LICENSE).
