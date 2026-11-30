use std::collections::HashSet;
use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("Action refusée pour des raisons de sécurité sur le chemin système : {0}")]
    ProtectedPath(PathBuf),
    #[error("Impossible de déplacer vers la corbeille : {0}")]
    Trash(String),
    #[error("Erreur d'entrée/sortie : {0}")]
    Io(#[from] std::io::Error),
    #[error("Impossible d'ouvrir le chemin : {0}")]
    Open(String),
    #[error("Aucun terminal compatible trouvé")]
    NoTerminal,
}

#[derive(Clone, Debug)]
pub struct MountInfo {
    pub device: String,
    pub mount_point: PathBuf,
    pub fs_type: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

impl MountInfo {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.free_bytes)
    }

    pub fn used_ratio(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            self.used_bytes() as f32 / self.total_bytes as f32
        }
    }
}

/// Guard against accidentally deleting critical Linux system roots.
fn ensure_safe_to_delete(path: &Path) -> Result<(), PlatformError> {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    const PROTECTED: &[&str] = &[
        "/", "/bin", "/boot", "/dev", "/etc", "/home", "/lib", "/lib64", "/mnt", "/opt", "/proc",
        "/root", "/run", "/sbin", "/srv", "/sys", "/tmp", "/usr", "/var",
    ];
    let s = canonical.to_string_lossy();
    if PROTECTED.iter().any(|&p| p == s) {
        return Err(PlatformError::ProtectedPath(canonical));
    }
    Ok(())
}

/// Move a file or directory to the FreeDesktop XDG Trash.
pub fn move_to_trash(path: &Path) -> Result<(), PlatformError> {
    ensure_safe_to_delete(path)?;
    trash::delete(path).map_err(|e| PlatformError::Trash(e.to_string()))
}

/// Permanently delete a file or directory (irreversible).
pub fn delete_permanently(path: &Path) -> Result<(), PlatformError> {
    ensure_safe_to_delete(path)?;
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Open a file or folder with the default desktop application (`xdg-open`).
pub fn open_path(path: &Path) -> Result<(), PlatformError> {
    open::that_detached(path).map_err(|e| PlatformError::Open(e.to_string()))
}

/// Reveal and highlight a file in the user's file manager via D-Bus `FileManager1`,
/// falling back to opening the parent directory with `xdg-open`.
pub fn reveal_in_file_manager(path: &Path) -> Result<(), PlatformError> {
    let uri = format!("file://{}", percent_encode_path(path));
    let dbus_ok = Command::new("dbus-send")
        .args([
            "--session",
            "--dest=org.freedesktop.FileManager1",
            "--type=method_call",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
            &format!("array:string:{uri}"),
            "string:",
        ])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if dbus_ok {
        return Ok(());
    }

    let target = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    open_path(target)
}

fn percent_encode_path(path: &Path) -> String {
    let bytes = path.as_os_str().as_bytes();
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

/// Launch a terminal emulator in `dir`.
pub fn open_terminal_at(dir: &Path) -> Result<(), PlatformError> {
    let target = if dir.is_dir() {
        dir
    } else {
        dir.parent().unwrap_or(dir)
    };

    if let Ok(term) = std::env::var("TERMINAL") {
        if !term.trim().is_empty()
            && Command::new(&term).current_dir(target).spawn().is_ok()
        {
            return Ok(());
        }
    }

    let candidates: &[(&str, &[&str])] = &[
        ("konsole", &["--workdir"]),
        ("gnome-terminal", &["--working-directory"]),
        ("xfce4-terminal", &["--working-directory"]),
        ("alacritty", &["--working-directory"]),
        ("kitty", &["--directory"]),
        ("wezterm", &["start", "--cwd"]),
        ("foot", &["--working-directory"]),
        ("tilix", &["--working-directory"]),
        ("xterm", &[]),
    ];

    for &(bin, args) in candidates {
        let mut cmd = Command::new(bin);
        if args.is_empty() {
            cmd.current_dir(target);
        } else {
            cmd.args(args).arg(target);
        }
        if cmd.spawn().is_ok() {
            return Ok(());
        }
    }

    Err(PlatformError::NoTerminal)
}

/// Open a native Linux directory picker using `zenity`, `kdialog`, or `yad`.
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    let title_arg = format!("--title={title}");
    let candidates: &[(&str, Vec<&str>)] = &[
        ("zenity", vec!["--file-selection", "--directory", &title_arg]),
        ("kdialog", vec!["--getexistingdirectory", "."]),
        ("yad", vec!["--file", "--directory", &title_arg]),
    ];

    for (bin, args) in candidates {
        if let Ok(out) = Command::new(bin).args(args).output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(PathBuf::from(s));
                }
            }
            // The dialog tool existed and was cancelled by the user.
            return None;
        }
    }
    None
}

fn statvfs_space(path: &Path) -> Option<(u64, u64)> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return None;
    }
    let frsize = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    let free = (stat.f_bavail as u64).saturating_mul(frsize);
    let total = (stat.f_blocks as u64).saturating_mul(frsize);
    Some((free, total))
}

/// List physical/user-relevant mounted volumes from `/proc/mounts`.
pub fn list_mounted_volumes() -> Vec<MountInfo> {
    let Ok(content) = fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };

    const IGNORED_FS: &[&str] = &[
        "proc",
        "sysfs",
        "devtmpfs",
        "devpts",
        "tmpfs",
        "cgroup",
        "cgroup2",
        "pstore",
        "securityfs",
        "debugfs",
        "tracefs",
        "configfs",
        "fusectl",
        "mqueue",
        "hugetlbfs",
        "autofs",
        "binfmt_misc",
        "overlay",
        "squashfs",
        "nsfs",
        "ramfs",
        "rpc_pipefs",
        "fuse.portal",
        "fuse.gvfsd-fuse",
        "efivarfs",
    ];

    let mut seen_mounts = HashSet::new();
    let mut volumes = Vec::new();

    for line in content.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let device = parts[0];
        let mount_raw = parts[1].replace("\\040", " ");
        let fs_type = parts[2];

        if IGNORED_FS.contains(&fs_type) {
            continue;
        }
        if mount_raw.starts_with("/snap/") || mount_raw.starts_with("/run/") {
            continue;
        }
        if !seen_mounts.insert(mount_raw.clone()) {
            continue;
        }

        let mount_point = PathBuf::from(&mount_raw);
        let Some((free_bytes, total_bytes)) = statvfs_space(&mount_point) else {
            continue;
        };
        if total_bytes == 0 {
            continue;
        }

        volumes.push(MountInfo {
            device: device.to_string(),
            mount_point,
            fs_type: fs_type.to_string(),
            total_bytes,
            free_bytes,
        });
    }

    volumes.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    volumes
}
