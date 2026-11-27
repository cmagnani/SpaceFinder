use crate::tree::{FileTree, Node, NodeFlags, NodeId, SizeMode};
use crossbeam_channel::Sender;
use dashmap::DashSet;
use rayon::prelude::*;
use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct ScanOptions {
    /// Stay on the same filesystem (`st_dev == root_dev`), skipping `/proc`, `/sys`, network mounts, etc.
    pub one_file_system: bool,
    /// Follow symlinks (disabled by default to prevent cycles and double-counting).
    pub follow_symlinks: bool,
    /// Query `statvfs` on the root path to compute free space on the volume.
    pub query_free_space: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            one_file_system: true,
            follow_symlinks: false,
            query_free_space: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ScanProgress {
    pub files_scanned: u64,
    pub dirs_scanned: u64,
    pub bytes_allocated: u64,
    pub bytes_apparent: u64,
    pub unreadable_dirs: u64,
    pub current_path: String,
}

#[derive(Clone, Debug)]
pub enum ScanError {
    Cancelled,
    NotFound(PathBuf),
    Io(String),
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScanError::Cancelled => write!(f, "Scan annulé"),
            ScanError::NotFound(p) => write!(f, "Chemin introuvable : {}", p.display()),
            ScanError::Io(e) => write!(f, "Erreur d'entrée/sortie : {e}"),
        }
    }
}

impl std::error::Error for ScanError {}

struct TempNode {
    name: String,
    allocated_size: u64,
    apparent_size: u64,
    mtime_secs: i64,
    file_count: u32,
    dir_count: u32,
    flags: NodeFlags,
    children: Vec<TempNode>,
}

struct ScanContext {
    options: ScanOptions,
    root_dev: u64,
    seen_inodes: DashSet<(u64, u64)>,
    cancel: Arc<AtomicBool>,
    files_scanned: AtomicU64,
    dirs_scanned: AtomicU64,
    bytes_allocated: AtomicU64,
    bytes_apparent: AtomicU64,
    unreadable_dirs: AtomicU64,
    skipped_hardlinks: AtomicU64,
    progress_tx: Option<Sender<ScanProgress>>,
}

impl ScanContext {
    #[inline]
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn maybe_report(&self, current_path: &Path) {
        let Some(tx) = &self.progress_tx else {
            return;
        };
        let dirs = self.dirs_scanned.load(Ordering::Relaxed);
        if dirs % 64 == 0 {
            let _ = tx.try_send(ScanProgress {
                files_scanned: self.files_scanned.load(Ordering::Relaxed),
                dirs_scanned: dirs,
                bytes_allocated: self.bytes_allocated.load(Ordering::Relaxed),
                bytes_apparent: self.bytes_apparent.load(Ordering::Relaxed),
                unreadable_dirs: self.unreadable_dirs.load(Ordering::Relaxed),
                current_path: current_path.to_string_lossy().into_owned(),
            });
        }
    }
}

/// Query `(free_bytes_for_unprivileged, total_bytes)` on the filesystem containing `path`.
pub fn query_fs_space(path: &Path) -> Option<(u64, u64)> {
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

fn scan_dir_recursive(path: &Path, name: String, ctx: &ScanContext) -> Option<TempNode> {
    if ctx.is_cancelled() {
        return None;
    }

    ctx.dirs_scanned.fetch_add(1, Ordering::Relaxed);
    ctx.maybe_report(path);

    let meta = if ctx.options.follow_symlinks {
        fs::metadata(path)
    } else {
        fs::symlink_metadata(path)
    };
    let dir_mtime = meta.as_ref().map(|m| m.mtime()).unwrap_or(0);
    let dir_own_alloc = meta.as_ref().map(|m| m.blocks().saturating_mul(512)).unwrap_or(0);

    let read_dir = match fs::read_dir(path) {
        Ok(rd) => rd,
        Err(_) => {
            ctx.unreadable_dirs.fetch_add(1, Ordering::Relaxed);
            return Some(TempNode {
                name,
                allocated_size: dir_own_alloc,
                apparent_size: 0,
                mtime_secs: dir_mtime,
                file_count: 0,
                dir_count: 0,
                flags: NodeFlags::IS_DIR | NodeFlags::UNREADABLE,
                children: Vec::new(),
            });
        }
    };

    let mut subdirs: Vec<(PathBuf, String)> = Vec::new();
    let mut file_children: Vec<TempNode> = Vec::new();

    for entry_res in read_dir {
        if ctx.is_cancelled() {
            return None;
        }
        let Ok(entry) = entry_res else {
            continue;
        };
        let child_path = entry.path();
        let child_name = entry.file_name().to_string_lossy().into_owned();

        let child_meta = if ctx.options.follow_symlinks {
            fs::metadata(&child_path)
        } else {
            fs::symlink_metadata(&child_path)
        };
        let Ok(cmeta) = child_meta else {
            continue;
        };

        let ftype = cmeta.file_type();
        if ftype.is_symlink() {
            let alloc = cmeta.blocks().saturating_mul(512);
            let appar = cmeta.size();
            ctx.files_scanned.fetch_add(1, Ordering::Relaxed);
            ctx.bytes_allocated.fetch_add(alloc, Ordering::Relaxed);
            ctx.bytes_apparent.fetch_add(appar, Ordering::Relaxed);
            file_children.push(TempNode {
                name: child_name,
                allocated_size: alloc,
                apparent_size: appar,
                mtime_secs: cmeta.mtime(),
                file_count: 1,
                dir_count: 0,
                flags: NodeFlags::IS_SYMLINK,
                children: Vec::new(),
            });
            continue;
        }

        if ftype.is_dir() {
            if ctx.options.one_file_system && cmeta.dev() != ctx.root_dev {
                // Record mount boundary as an empty marker so the user can see it exists without recursing.
                file_children.push(TempNode {
                    name: child_name,
                    allocated_size: 0,
                    apparent_size: 0,
                    mtime_secs: cmeta.mtime(),
                    file_count: 0,
                    dir_count: 0,
                    flags: NodeFlags::IS_DIR | NodeFlags::MOUNT_BOUNDARY,
                    children: Vec::new(),
                });
                continue;
            }
            subdirs.push((child_path, child_name));
            continue;
        }

        // Regular file (or fifo/socket/device)
        let mut alloc = cmeta.blocks().saturating_mul(512);
        let mut appar = cmeta.size();

        // Deduplicate hardlinks only when nlink > 1 (avoids hashing 99%+ of normal files).
        if cmeta.nlink() > 1 {
            let key = (cmeta.dev(), cmeta.ino());
            if !ctx.seen_inodes.insert(key) {
                ctx.skipped_hardlinks.fetch_add(1, Ordering::Relaxed);
                alloc = 0;
                appar = 0;
            }
        }

        ctx.files_scanned.fetch_add(1, Ordering::Relaxed);
        ctx.bytes_allocated.fetch_add(alloc, Ordering::Relaxed);
        ctx.bytes_apparent.fetch_add(appar, Ordering::Relaxed);

        file_children.push(TempNode {
            name: child_name,
            allocated_size: alloc,
            apparent_size: appar,
            mtime_secs: cmeta.mtime(),
            file_count: 1,
            dir_count: 0,
            flags: NodeFlags::empty(),
            children: Vec::new(),
        });
    }

    // Parallelize subdirectory scanning with rayon when there are multiple subdirectories.
    let dir_children: Vec<TempNode> = if subdirs.len() >= 2 {
        subdirs
            .into_par_iter()
            .filter_map(|(sub_path, sub_name)| scan_dir_recursive(&sub_path, sub_name, ctx))
            .collect()
    } else {
        subdirs
            .into_iter()
            .filter_map(|(sub_path, sub_name)| scan_dir_recursive(&sub_path, sub_name, ctx))
            .collect()
    };

    if ctx.is_cancelled() {
        return None;
    }

    let mut children = file_children;
    children.extend(dir_children);

    let mut total_alloc = dir_own_alloc;
    let mut total_appar = 0u64;
    let mut total_files = 0u32;
    let mut total_dirs = 0u32;
    let mut latest_mtime = dir_mtime;

    for ch in &children {
        total_alloc = total_alloc.saturating_add(ch.allocated_size);
        total_appar = total_appar.saturating_add(ch.apparent_size);
        total_files = total_files.saturating_add(ch.file_count);
        total_dirs = total_dirs.saturating_add(ch.dir_count);
        if ch.flags.contains(NodeFlags::IS_DIR) {
            total_dirs = total_dirs.saturating_add(1);
        }
        if ch.mtime_secs > latest_mtime {
            latest_mtime = ch.mtime_secs;
        }
    }

    Some(TempNode {
        name,
        allocated_size: total_alloc,
        apparent_size: total_appar,
        mtime_secs: latest_mtime,
        file_count: total_files,
        dir_count: total_dirs,
        flags: NodeFlags::IS_DIR,
        children,
    })
}

fn flatten_into_arena(
    tree: &mut FileTree,
    temp: TempNode,
    parent: Option<NodeId>,
    depth: u16,
) -> NodeId {
    let (name_offset, name_len) = tree.push_name(&temp.name);
    let my_id = NodeId(tree.nodes.len() as u32);
    tree.nodes.push(Node {
        name_offset,
        name_len,
        depth,
        parent,
        children_start: 0,
        children_len: 0,
        allocated_size: temp.allocated_size,
        apparent_size: temp.apparent_size,
        mtime_secs: temp.mtime_secs,
        file_count: temp.file_count,
        dir_count: temp.dir_count,
        flags: temp.flags,
    });

    if !temp.children.is_empty() {
        let mut child_ids = Vec::with_capacity(temp.children.len());
        for ch in temp.children {
            let cid = flatten_into_arena(tree, ch, Some(my_id), depth.saturating_add(1));
            child_ids.push(cid);
        }
        let start = tree.children_indices.len() as u32;
        let len = child_ids.len() as u32;
        tree.children_indices.extend(child_ids);
        let n = &mut tree.nodes[my_id.index()];
        n.children_start = start;
        n.children_len = len;
    }

    my_id
}

/// Scan `root` in parallel and build a contiguous `FileTree` sorted by allocated size.
pub fn scan_directory(
    root: &Path,
    options: ScanOptions,
    cancel: Arc<AtomicBool>,
    progress_tx: Option<Sender<ScanProgress>>,
) -> Result<FileTree, ScanError> {
    let start_time = Instant::now();

    let canonical = fs::canonicalize(root).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ScanError::NotFound(root.to_path_buf())
        } else {
            ScanError::Io(e.to_string())
        }
    })?;

    let root_meta = fs::metadata(&canonical).map_err(|e| ScanError::Io(e.to_string()))?;
    if !root_meta.is_dir() {
        return Err(ScanError::Io(format!(
            "{} n'est pas un dossier",
            canonical.display()
        )));
    }

    let root_name = canonical
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| canonical.to_string_lossy().into_owned());

    let ctx = ScanContext {
        options: options.clone(),
        root_dev: root_meta.dev(),
        seen_inodes: DashSet::new(),
        cancel,
        files_scanned: AtomicU64::new(0),
        dirs_scanned: AtomicU64::new(0),
        bytes_allocated: AtomicU64::new(0),
        bytes_apparent: AtomicU64::new(0),
        unreadable_dirs: AtomicU64::new(0),
        skipped_hardlinks: AtomicU64::new(0),
        progress_tx,
    };

    let temp_root =
        scan_dir_recursive(&canonical, root_name, &ctx).ok_or(ScanError::Cancelled)?;

    let mut tree = FileTree::new(canonical.clone());
    tree.root = flatten_into_arena(&mut tree, temp_root, None, 0);
    tree.unreadable_count = ctx.unreadable_dirs.load(Ordering::Relaxed);
    tree.skipped_hardlinks = ctx.skipped_hardlinks.load(Ordering::Relaxed);
    tree.scan_duration_ms = start_time.elapsed().as_millis() as u64;

    if options.query_free_space {
        if let Some((free, total)) = query_fs_space(&canonical) {
            tree.free_space_bytes = Some(free);
            tree.total_fs_bytes = Some(total);
        }
    }

    tree.sort_by_size(SizeMode::Allocated);
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn test_scan_and_hardlink_dedup() {
        let tmp = TempDir::new().unwrap();
        let sub = tmp.path().join("subdir");
        fs::create_dir(&sub).unwrap();

        let f1 = tmp.path().join("a.bin");
        let mut file = File::create(&f1).unwrap();
        file.write_all(&vec![42u8; 8192]).unwrap();
        file.sync_all().unwrap();

        // Create a hard link to a.bin inside subdir
        let f2 = sub.join("a_hardlink.bin");
        fs::hard_link(&f1, &f2).unwrap();

        let tree = scan_directory(
            tmp.path(),
            ScanOptions::default(),
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .unwrap();

        assert_eq!(tree.skipped_hardlinks, 1);
        assert_eq!(tree.node(tree.root).apparent_size, 8192);
        assert_eq!(tree.node(tree.root).file_count, 2);
    }

    #[test]
    fn test_mark_deleted_updates_ancestors() {
        let tmp = TempDir::new().unwrap();
        let sub = tmp.path().join("folder");
        fs::create_dir(&sub).unwrap();
        let f1 = sub.join("big.bin");
        fs::write(&f1, vec![1u8; 16384]).unwrap();

        let mut tree = scan_directory(
            tmp.path(),
            ScanOptions::default(),
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .unwrap();

        let before = tree.node(tree.root).apparent_size;
        assert_eq!(before, 16384);

        let folder_id = tree.children(tree.root)[0];
        let file_id = tree.children(folder_id)[0];
        tree.mark_deleted(file_id);

        assert_eq!(tree.node(tree.root).apparent_size, 0);
        assert_eq!(tree.node(folder_id).apparent_size, 0);
        assert!(tree.children(folder_id).is_empty());
    }
}
