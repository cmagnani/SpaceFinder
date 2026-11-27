# SpaceFinder

*[Version française](README.md)*

A fast, lightweight disk space analyzer for Linux inspired by **SpaceMonger 1.4**, written in **Rust** with **egui/eframe**.

## Features

- **Nested Squarified Treemap**: Displays directories with framed headers and proportional tiles, an optional hatched **Free Space** block, and a floating hover HUD card showing size, percentage, file count, and age.
- **Fast Parallel Linux Scanner**: Multi-threaded traversal (`rayon`) with hard-link deduplication (`(st_dev, st_ino)`), single-filesystem boundary protection (`--one-file-system` by default to skip `/proc`, `/sys`, `/dev`, and network mounts), live progress reporting, and instant cancellation.
- **Modern UI & Visual Modes**:
  - **Dark & Light themes** with native Linux system fonts (`fc-match`).
  - Color coding by **Depth** (SpaceMonger 1.4 style), **File Type**, or **Modification Age (`mtime`)**.
  - Toggle between **Allocated Disk Size (`st_blocks`)** and **Apparent Size (`st_size`)**.
  - Real-time search filter (`Ctrl+F`), clickable breadcrumb bar, and collapsible side panel with proportional size bars.
- **Linux Desktop Integration**:
  - Safe **FreeDesktop XDG Trash** deletion (plus confirmed permanent delete with critical system path protection).
  - Reveal in file manager via D-Bus (`org.freedesktop.FileManager1`) with `xdg-open` fallback.
  - Open terminal in directory, copy path, subtree rescan, and mounted volume dashboard (`/proc/mounts`).
- **Compact Native Binary**: ~3.6 MB release binary with minimal dynamic dependencies (`libc`, `libm`, `libgcc_s`).

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+O` | Open folder picker |
| `Ctrl+F` | Search / filter current view |
| `Double-click` / `Enter` | Zoom into selected folder |
| `Backspace` / `Alt+Up` / Mouse Back | Zoom out one level |
| `Home` | Zoom back to scanned root |
| `F5` | Rescan current view |
| `Delete` | Move selected item to Trash |
| `Shift+Delete` | Permanently delete selected item (with confirmation) |
| `Escape` | Clear search / close dialog |

## Building from Source

Requires Rust (stable) and standard Linux desktop libraries (`fontconfig`, OpenGL/Wayland/X11).

```bash
git clone https://github.com/cmagnani/SpaceFinder.git
cd SpaceFinder
cargo build --release -p spacefinder-ui
./target/release/spacefinder
```

You can also pass a target directory directly on the command line:

```bash
./target/release/spacefinder ~
```

## Packaging (Debian, Arch/Manjaro, Fedora, Portable `.tar.gz`)

```bash
./packaging/build-packages.sh
```

This builds and outputs the following artifacts into `dist/`:

- `spacefinder_<version>_amd64.deb` (Debian / Ubuntu)
- `spacefinder-<version>-1-x86_64.pkg.tar.zst` (Arch Linux / Manjaro)
- `spacefinder-<version>-1.fc41.x86_64.rpm` (Fedora / RHEL)
- `spacefinder-<version>-linux-x86_64.tar.gz` (Portable archive with user-level `install.sh`)

## Workspace Architecture

- `crates/spacefinder-core`: Arena-based file tree, parallel POSIX scanner, squarified treemap layout engine, and unit tests.
- `crates/spacefinder-platform`: Linux desktop integration (XDG Trash, D-Bus `FileManager1`, terminal launcher, `zenity`/`kdialog` folder picker, `/proc/mounts`).
- `crates/spacefinder-ui`: Desktop application built with `egui`/`eframe`.
- `crates/spacefinder-cli`: Lightweight CLI utility for scanning and layout benchmarking.

## License

MIT — see [LICENSE](LICENSE).
