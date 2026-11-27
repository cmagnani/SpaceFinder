use spacefinder_core::{
    compute_treemap, format_bytes, format_count, scan_directory, LayoutConfig, Rect, ScanOptions,
    SizeMode,
};
use std::env;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let target = env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    println!("Scanning {} ...", target.display());
    let tree = match scan_directory(
        &target,
        ScanOptions::default(),
        Arc::new(AtomicBool::new(false)),
        None,
    ) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Erreur: {e}");
            std::process::exit(1);
        }
    };

    let root = tree.node(tree.root);
    println!(
        "Terminé en {} ms — {} fichiers, {} dossiers",
        tree.scan_duration_ms,
        format_count(root.file_count as u64),
        format_count(root.dir_count as u64)
    );
    println!(
        "Disque alloué : {} | Taille apparente : {} | Hardlinks dédupliqués : {} | Inaccessibles : {}",
        format_bytes(root.allocated_size),
        format_bytes(root.apparent_size),
        tree.skipped_hardlinks,
        tree.unreadable_count
    );
    if let (Some(free), Some(total)) = (tree.free_space_bytes, tree.total_fs_bytes) {
        println!(
            "Volume : {} libres / {} total",
            format_bytes(free),
            format_bytes(total)
        );
    }

    let t_layout = Instant::now();
    let rects = compute_treemap(
        &tree,
        tree.root,
        Rect::new(0.0, 0.0, 1280.0, 720.0),
        &LayoutConfig::default(),
    );
    println!(
        "Layout 1280x720 : {} rectangles visibles calculés en {:.2} ms",
        rects.len(),
        t_layout.elapsed().as_secs_f64() * 1000.0
    );

    println!("\nTop 10 entrées :");
    for &cid in tree.children(tree.root).iter().take(10) {
        let cn = tree.node(cid);
        let tag = if cn.is_dir() { "[DIR]" } else { "     " };
        println!(
            "  {:>10}  {} {}",
            format_bytes(cn.size(SizeMode::Allocated)),
            tag,
            tree.name(cid)
        );
    }
}
