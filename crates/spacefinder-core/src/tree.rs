use bitflags::bitflags;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NodeId(pub u32);

impl NodeId {
    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

bitflags! {
    #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
    pub struct NodeFlags: u8 {
        const IS_DIR         = 0b0000_0001;
        const IS_SYMLINK     = 0b0000_0010;
        const UNREADABLE     = 0b0000_0100;
        const FREE_SPACE     = 0b0000_1000;
        const MOUNT_BOUNDARY = 0b0001_0000;
        const DELETED        = 0b0010_0000;
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SizeMode {
    /// Actual disk space allocated (`st_blocks * 512`).
    #[default]
    Allocated,
    /// Logical file size (`st_size`).
    Apparent,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub name_offset: u32,
    pub name_len: u16,
    pub depth: u16,
    pub parent: Option<NodeId>,
    pub children_start: u32,
    pub children_len: u32,
    pub allocated_size: u64,
    pub apparent_size: u64,
    pub mtime_secs: i64,
    pub file_count: u32,
    pub dir_count: u32,
    pub flags: NodeFlags,
}

impl Node {
    #[inline]
    pub fn size(&self, mode: SizeMode) -> u64 {
        match mode {
            SizeMode::Allocated => self.allocated_size,
            SizeMode::Apparent => self.apparent_size,
        }
    }

    #[inline]
    pub fn is_dir(&self) -> bool {
        self.flags.contains(NodeFlags::IS_DIR)
    }

    #[inline]
    pub fn is_free_space(&self) -> bool {
        self.flags.contains(NodeFlags::FREE_SPACE)
    }

    #[inline]
    pub fn is_deleted(&self) -> bool {
        self.flags.contains(NodeFlags::DELETED)
    }
}

#[derive(Clone, Debug)]
pub struct FileTree {
    pub root_path: PathBuf,
    pub nodes: Vec<Node>,
    pub names: String,
    pub children_indices: Vec<NodeId>,
    pub root: NodeId,
    pub free_space_bytes: Option<u64>,
    pub total_fs_bytes: Option<u64>,
    pub unreadable_count: u64,
    pub skipped_hardlinks: u64,
    pub scan_duration_ms: u64,
}

impl FileTree {
    pub fn new(root_path: PathBuf) -> Self {
        Self {
            root_path,
            nodes: Vec::new(),
            names: String::new(),
            children_indices: Vec::new(),
            root: NodeId(0),
            free_space_bytes: None,
            total_fs_bytes: None,
            unreadable_count: 0,
            skipped_hardlinks: 0,
            scan_duration_ms: 0,
        }
    }

    #[inline]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    #[inline]
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.index()]
    }

    #[inline]
    pub fn name(&self, id: NodeId) -> &str {
        let n = self.node(id);
        let start = n.name_offset as usize;
        let end = start + n.name_len as usize;
        &self.names[start..end]
    }

    pub fn extension(&self, id: NodeId) -> Option<&str> {
        let n = self.node(id);
        if n.is_dir() {
            return None;
        }
        let name = self.name(id);
        let dot = name.rfind('.')?;
        if dot == 0 || dot + 1 >= name.len() {
            return None;
        }
        Some(&name[dot + 1..])
    }

    #[inline]
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        let n = self.node(id);
        let start = n.children_start as usize;
        let end = start + n.children_len as usize;
        &self.children_indices[start..end]
    }

    pub fn push_name(&mut self, name: &str) -> (u32, u16) {
        let offset = self.names.len() as u32;
        let truncated = if name.len() > u16::MAX as usize {
            &name[..u16::MAX as usize]
        } else {
            name
        };
        self.names.push_str(truncated);
        (offset, truncated.len() as u16)
    }

    /// Reconstruct the full filesystem path for a node.
    pub fn full_path(&self, id: NodeId) -> PathBuf {
        if id == self.root {
            return self.root_path.clone();
        }
        let mut parts: Vec<&str> = Vec::new();
        let mut cur = Some(id);
        while let Some(cid) = cur {
            if cid == self.root {
                break;
            }
            parts.push(self.name(cid));
            cur = self.node(cid).parent;
        }
        let mut path = self.root_path.clone();
        for part in parts.into_iter().rev() {
            path.push(part);
        }
        path
    }

    /// Return the chain of ancestors from root down to `id` (inclusive).
    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        let mut chain = Vec::new();
        let mut cur = Some(id);
        while let Some(cid) = cur {
            chain.push(cid);
            cur = self.node(cid).parent;
        }
        chain.reverse();
        chain
    }

    /// Sort every directory's children in descending order of size.
    pub fn sort_by_size(&mut self, mode: SizeMode) {
        let nodes = &self.nodes;
        for n in nodes {
            if n.children_len > 1 {
                let start = n.children_start as usize;
                let end = start + n.children_len as usize;
                self.children_indices[start..end]
                    .sort_unstable_by(|a, b| nodes[b.index()].size(mode).cmp(&nodes[a.index()].size(mode)));
            }
        }
    }

    /// Mark a node as deleted, remove it from its parent's children slice, and propagate deltas up to root.
    pub fn mark_deleted(&mut self, id: NodeId) {
        if id == self.root || self.node(id).is_deleted() {
            return;
        }
        let alloc = self.node(id).allocated_size;
        let appar = self.node(id).apparent_size;
        let files = self.node(id).file_count;
        let dirs = self.node(id).dir_count + u32::from(self.node(id).is_dir());
        let parent_id = self.node(id).parent;

        self.node_mut(id).flags.insert(NodeFlags::DELETED);
        self.node_mut(id).allocated_size = 0;
        self.node_mut(id).apparent_size = 0;

        if let Some(pid) = parent_id {
            let start = self.node(pid).children_start as usize;
            let len = self.node(pid).children_len as usize;
            if let Some(pos) = self.children_indices[start..start + len]
                .iter()
                .position(|&c| c == id)
            {
                // Shift remaining children left inside the parent's slice and decrement len.
                self.children_indices.copy_within(start + pos + 1..start + len, start + pos);
                self.node_mut(pid).children_len -= 1;
            }
        }

        let mut cur = parent_id;
        while let Some(cid) = cur {
            let n = self.node_mut(cid);
            n.allocated_size = n.allocated_size.saturating_sub(alloc);
            n.apparent_size = n.apparent_size.saturating_sub(appar);
            n.file_count = n.file_count.saturating_sub(files);
            n.dir_count = n.dir_count.saturating_sub(dirs);
            cur = n.parent;
        }

        if let Some(free) = &mut self.free_space_bytes {
            *free = free.saturating_add(alloc);
        }
    }

    /// Replace a directory node's subtree with a freshly scanned `FileTree`, propagating deltas to ancestors.
    pub fn replace_subtree(&mut self, target_id: NodeId, sub: FileTree, sort_mode: SizeMode) {
        if target_id == self.root {
            *self = sub;
            return;
        }

        let old_alloc = self.node(target_id).allocated_size;
        let old_appar = self.node(target_id).apparent_size;
        let old_files = self.node(target_id).file_count;
        let old_dirs = self.node(target_id).dir_count;
        let base_depth = self.node(target_id).depth;

        let sub_root = sub.node(sub.root);
        let new_alloc = sub_root.allocated_size;
        let new_appar = sub_root.apparent_size;
        let new_files = sub_root.file_count;
        let new_dirs = sub_root.dir_count;

        // Copy all descendants of `sub.root` into `self`.
        let mut id_map = vec![NodeId(0); sub.nodes.len()];
        id_map[sub.root.index()] = target_id;

        // First allocate new NodeIds for every non-root node in `sub`.
        for (i, sn) in sub.nodes.iter().enumerate() {
            if i == sub.root.index() {
                continue;
            }
            let (name_offset, name_len) = self.push_name(sub.name(NodeId(i as u32)));
            let new_id = NodeId(self.nodes.len() as u32);
            id_map[i] = new_id;
            self.nodes.push(Node {
                name_offset,
                name_len,
                depth: base_depth.saturating_add(sn.depth),
                parent: None, // filled below
                children_start: 0,
                children_len: 0,
                allocated_size: sn.allocated_size,
                apparent_size: sn.apparent_size,
                mtime_secs: sn.mtime_secs,
                file_count: sn.file_count,
                dir_count: sn.dir_count,
                flags: sn.flags,
            });
        }

        // Wire parent pointers and children slices for all mapped nodes.
        for (i, sn) in sub.nodes.iter().enumerate() {
            let mapped_id = id_map[i];
            if i != sub.root.index() {
                if let Some(sp) = sn.parent {
                    self.nodes[mapped_id.index()].parent = Some(id_map[sp.index()]);
                }
            }
            let child_start = self.children_indices.len() as u32;
            let src_children = sub.children(NodeId(i as u32));
            for &sc in src_children {
                self.children_indices.push(id_map[sc.index()]);
            }
            let n = &mut self.nodes[mapped_id.index()];
            n.children_start = child_start;
            n.children_len = src_children.len() as u32;
        }

        // Update target_id's own stats.
        {
            let target = self.node_mut(target_id);
            target.allocated_size = new_alloc;
            target.apparent_size = new_appar;
            target.file_count = new_files;
            target.dir_count = new_dirs;
            target.mtime_secs = sub_root.mtime_secs;
            target.flags = sub_root.flags;
        }

        // Propagate deltas to ancestors.
        let mut cur = self.node(target_id).parent;
        while let Some(cid) = cur {
            let n = self.node_mut(cid);
            n.allocated_size = n.allocated_size.saturating_sub(old_alloc).saturating_add(new_alloc);
            n.apparent_size = n.apparent_size.saturating_sub(old_appar).saturating_add(new_appar);
            n.file_count = n.file_count.saturating_sub(old_files).saturating_add(new_files);
            n.dir_count = n.dir_count.saturating_sub(old_dirs).saturating_add(new_dirs);
            cur = n.parent;
        }

        if let Some(free) = sub.free_space_bytes {
            self.free_space_bytes = Some(free);
        }

        self.sort_by_size(sort_mode);
    }

    /// Case-insensitive substring search across all nodes inside `subtree_root`.
    pub fn search(&self, query: &str, subtree_root: NodeId, limit: usize) -> Vec<NodeId> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        let mut stack = vec![subtree_root];
        while let Some(id) = stack.pop() {
            if self.node(id).is_deleted() {
                continue;
            }
            if id != subtree_root && self.name(id).to_lowercase().contains(&q) {
                results.push(id);
                if results.len() >= limit {
                    break;
                }
            }
            for &child in self.children(id) {
                stack.push(child);
            }
        }
        results
    }
}
