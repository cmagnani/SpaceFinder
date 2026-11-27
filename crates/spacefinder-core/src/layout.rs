use crate::tree::{FileTree, NodeId, SizeMode};

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    #[inline]
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x,
            y,
            w: w.max(0.0),
            h: h.max(0.0),
        }
    }

    #[inline]
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    #[inline]
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    #[inline]
    pub fn area(&self) -> f32 {
        self.w * self.h
    }

    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }

    #[inline]
    pub fn inset(&self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self::new(
            self.x + left,
            self.y + top,
            (self.w - left - right).max(0.0),
            (self.h - top - bottom).max(0.0),
        )
    }
}

#[derive(Copy, Clone, Debug)]
pub struct LayoutConfig {
    pub size_mode: SizeMode,
    pub show_free_space: bool,
    pub padding: f32,
    pub header_height: f32,
    pub min_rect_size: f32,
    pub max_depth: u16,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            size_mode: SizeMode::Allocated,
            show_free_space: true,
            padding: 3.0,
            header_height: 20.0,
            min_rect_size: 4.0,
            max_depth: 20,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LayoutRect {
    /// `None` represents the synthetic "Free Space" block.
    pub node_id: Option<NodeId>,
    pub rect: Rect,
    /// Present when a directory box is large enough to render a SpaceMonger-style header bar.
    pub header_rect: Option<Rect>,
    pub depth: u16,
    pub is_dir: bool,
    pub is_free_space: bool,
    pub size: u64,
}

#[derive(Copy, Clone)]
enum LayoutItem {
    Node(NodeId),
    FreeSpace,
}

/// Compute the SpaceMonger-style nested squarified treemap for `zoom_root` within `bounds`.
///
/// Rectangles are emitted in pre-order (parents before children), so hit-testing simply
/// scans the returned slice in reverse order.
pub fn compute_treemap(
    tree: &FileTree,
    zoom_root: NodeId,
    bounds: Rect,
    config: &LayoutConfig,
) -> Vec<LayoutRect> {
    let mut out = Vec::with_capacity(2048);
    if bounds.w < config.min_rect_size || bounds.h < config.min_rect_size {
        return out;
    }

    // If we are at the scanned root and free space is enabled, split the top-level bounds
    // between the scanned directory tree and the volume's free space.
    let show_free = config.show_free_space && zoom_root == tree.root;
    if show_free {
        if let Some(free_bytes) = tree.free_space_bytes {
            let root_size = tree.node(zoom_root).size(config.size_mode);
            if free_bytes > 0 && root_size > 0 {
                let items = if root_size >= free_bytes {
                    vec![
                        (LayoutItem::Node(zoom_root), root_size as f64),
                        (LayoutItem::FreeSpace, free_bytes as f64),
                    ]
                } else {
                    vec![
                        (LayoutItem::FreeSpace, free_bytes as f64),
                        (LayoutItem::Node(zoom_root), root_size as f64),
                    ]
                };
                let mut placed = Vec::with_capacity(2);
                squarify(&items, bounds, &mut placed);
                for (item, rect) in placed {
                    match item {
                        LayoutItem::FreeSpace => {
                            if rect.w >= config.min_rect_size && rect.h >= config.min_rect_size {
                                out.push(LayoutRect {
                                    node_id: None,
                                    rect,
                                    header_rect: None,
                                    depth: 0,
                                    is_dir: false,
                                    is_free_space: true,
                                    size: free_bytes,
                                });
                            }
                        }
                        LayoutItem::Node(id) => {
                            layout_node_recursive(tree, id, rect, 0, config, &mut out);
                        }
                    }
                }
                return out;
            }
        }
    }

    layout_node_recursive(tree, zoom_root, bounds, 0, config, &mut out);
    out
}

/// Find the deepest visible `LayoutRect` containing `(px, py)`.
pub fn hit_test(rects: &[LayoutRect], px: f32, py: f32) -> Option<&LayoutRect> {
    rects.iter().rev().find(|r| r.rect.contains(px, py))
}

fn layout_node_recursive(
    tree: &FileTree,
    id: NodeId,
    rect: Rect,
    rel_depth: u16,
    config: &LayoutConfig,
    out: &mut Vec<LayoutRect>,
) {
    if rect.w < config.min_rect_size || rect.h < config.min_rect_size {
        return;
    }

    let node = tree.node(id);
    if node.is_deleted() {
        return;
    }

    let size = node.size(config.size_mode);
    let is_dir = node.is_dir();

    if !is_dir {
        out.push(LayoutRect {
            node_id: Some(id),
            rect,
            header_rect: None,
            depth: rel_depth,
            is_dir: false,
            is_free_space: false,
            size,
        });
        return;
    }

    let show_header = rect.w >= 34.0
        && rect.h >= config.header_height + config.padding * 2.0 + config.min_rect_size;

    let header_rect = if show_header {
        Some(Rect::new(
            rect.x + 1.0,
            rect.y + 1.0,
            (rect.w - 2.0).max(0.0),
            config.header_height,
        ))
    } else {
        None
    };

    out.push(LayoutRect {
        node_id: Some(id),
        rect,
        header_rect,
        depth: rel_depth,
        is_dir: true,
        is_free_space: false,
        size,
    });

    if rel_depth >= config.max_depth {
        return;
    }

    let pad = if rect.w > 12.0 && rect.h > 12.0 {
        config.padding
    } else {
        0.5
    };
    let top_inset = if show_header {
        config.header_height + pad
    } else {
        pad
    };
    let inner = rect.inset(pad, top_inset, pad, pad);
    if inner.w < config.min_rect_size || inner.h < config.min_rect_size {
        return;
    }

    let children = tree.children(id);
    if children.is_empty() {
        return;
    }

    let mut items: Vec<(LayoutItem, f64)> = Vec::with_capacity(children.len());
    for &cid in children {
        let cn = tree.node(cid);
        if cn.is_deleted() {
            continue;
        }
        let csize = cn.size(config.size_mode);
        if csize > 0 {
            items.push((LayoutItem::Node(cid), csize as f64));
        }
    }
    if items.is_empty() {
        return;
    }

    // Ensure descending order (usually already sorted by FileTree::sort_by_size).
    items.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));

    let mut placed = Vec::with_capacity(items.len());
    squarify(&items, inner, &mut placed);

    for (item, child_rect) in placed {
        if let LayoutItem::Node(cid) = item {
            layout_node_recursive(tree, cid, child_rect, rel_depth + 1, config, out);
        }
    }
}

/// Bruls–Huizing–van Wijk squarified treemap algorithm.
/// Expects `items` sorted in descending order of positive weight.
fn squarify(items: &[(LayoutItem, f64)], bounds: Rect, out: &mut Vec<(LayoutItem, Rect)>) {
    let total_weight: f64 = items.iter().map(|(_, w)| *w).sum();
    if total_weight <= 0.0 || bounds.w <= 0.0 || bounds.h <= 0.0 {
        return;
    }

    let total_area = (bounds.w as f64) * (bounds.h as f64);
    let scale = total_area / total_weight;

    // Convert weights to target pixel areas.
    let areas: Vec<(LayoutItem, f64)> = items.iter().map(|&(it, w)| (it, w * scale)).collect();

    let mut rem = bounds;
    let mut idx = 0;

    while idx < areas.len() && rem.w > 0.0 && rem.h > 0.0 {
        let short_side = rem.w.min(rem.h) as f64;
        if short_side <= 0.0 {
            break;
        }

        let mut row_end = idx + 1;
        let mut row_sum = areas[idx].1;
        let mut row_min = areas[idx].1;
        let mut row_max = areas[idx].1;
        let mut best_worst = worst_ratio(row_sum, row_min, row_max, short_side);

        while row_end < areas.len() {
            let next_area = areas[row_end].1;
            let cand_sum = row_sum + next_area;
            let cand_min = row_min.min(next_area);
            let cand_max = row_max.max(next_area);
            let cand_worst = worst_ratio(cand_sum, cand_min, cand_max, short_side);

            if cand_worst <= best_worst {
                row_sum = cand_sum;
                row_min = cand_min;
                row_max = cand_max;
                best_worst = cand_worst;
                row_end += 1;
            } else {
                break;
            }
        }

        layout_row(&areas[idx..row_end], row_sum, &mut rem, out);
        idx = row_end;
    }
}

#[inline]
fn worst_ratio(sum: f64, min_a: f64, max_a: f64, short_side: f64) -> f64 {
    if min_a <= 0.0 || short_side <= 0.0 {
        return f64::INFINITY;
    }
    let s2 = sum * sum;
    let w2 = short_side * short_side;
    let r1 = (w2 * max_a) / s2;
    let r2 = s2 / (w2 * min_a);
    r1.max(r2)
}

fn layout_row(
    row: &[(LayoutItem, f64)],
    row_sum: f64,
    rem: &mut Rect,
    out: &mut Vec<(LayoutItem, Rect)>,
) {
    if row.is_empty() || row_sum <= 0.0 {
        return;
    }

    if rem.w >= rem.h {
        // Vertical strip along the left edge of `rem`.
        let strip_w = ((row_sum / rem.h as f64) as f32).min(rem.w);
        let mut y = rem.y;
        let max_y = rem.bottom();
        for (i, &(item, area)) in row.iter().enumerate() {
            let h = if i + 1 == row.len() {
                (max_y - y).max(0.0)
            } else if strip_w > 0.0 {
                ((area / strip_w as f64) as f32).min((max_y - y).max(0.0))
            } else {
                0.0
            };
            out.push((item, Rect::new(rem.x, y, strip_w, h)));
            y += h;
        }
        rem.x += strip_w;
        rem.w = (rem.w - strip_w).max(0.0);
    } else {
        // Horizontal strip along the top edge of `rem`.
        let strip_h = ((row_sum / rem.w as f64) as f32).min(rem.h);
        let mut x = rem.x;
        let max_x = rem.right();
        for (i, &(item, area)) in row.iter().enumerate() {
            let w = if i + 1 == row.len() {
                (max_x - x).max(0.0)
            } else if strip_h > 0.0 {
                ((area / strip_h as f64) as f32).min((max_x - x).max(0.0))
            } else {
                0.0
            };
            out.push((item, Rect::new(x, rem.y, w, strip_h)));
            x += w;
        }
        rem.y += strip_h;
        rem.h = (rem.h - strip_h).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::{scan_directory, ScanOptions};
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use tempfile::TempDir;

    #[test]
    fn test_squarify_area_conservation_and_bounds() {
        let items = vec![
            (LayoutItem::Node(NodeId(1)), 600.0),
            (LayoutItem::Node(NodeId(2)), 600.0),
            (LayoutItem::Node(NodeId(3)), 400.0),
            (LayoutItem::Node(NodeId(4)), 300.0),
            (LayoutItem::Node(NodeId(5)), 200.0),
            (LayoutItem::Node(NodeId(6)), 200.0),
            (LayoutItem::Node(NodeId(7)), 100.0),
        ];
        let bounds = Rect::new(0.0, 0.0, 600.0, 400.0);
        let mut out = Vec::new();
        squarify(&items, bounds, &mut out);

        assert_eq!(out.len(), items.len());
        let sum_area: f32 = out.iter().map(|(_, r)| r.area()).sum();
        assert!((sum_area - bounds.area()).abs() < 2.0);

        for (_, r) in &out {
            assert!(r.x >= bounds.x - 0.01);
            assert!(r.y >= bounds.y - 0.01);
            assert!(r.right() <= bounds.right() + 0.05);
            assert!(r.bottom() <= bounds.bottom() + 0.05);
        }
    }

    #[test]
    fn test_compute_treemap_and_hit_test() {
        let tmp = TempDir::new().unwrap();
        let sub = tmp.path().join("media");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("video.mkv"), vec![0u8; 40_000]).unwrap();
        fs::write(tmp.path().join("readme.txt"), vec![0u8; 10_000]).unwrap();

        let tree = scan_directory(
            tmp.path(),
            ScanOptions {
                query_free_space: false,
                ..Default::default()
            },
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .unwrap();

        let cfg = LayoutConfig {
            size_mode: SizeMode::Apparent,
            show_free_space: false,
            ..Default::default()
        };
        let bounds = Rect::new(0.0, 0.0, 800.0, 600.0);
        let rects = compute_treemap(&tree, tree.root, bounds, &cfg);

        // Root + media dir + video.mkv + readme.txt
        assert!(rects.len() >= 4);

        // Hit-testing center of a leaf rect should return that leaf.
        let leaf = rects.iter().find(|r| !r.is_dir).unwrap();
        let hit = hit_test(
            &rects,
            leaf.rect.x + leaf.rect.w * 0.5,
            leaf.rect.y + leaf.rect.h * 0.5,
        )
        .unwrap();
        assert_eq!(hit.node_id, leaf.node_id);
    }
}
