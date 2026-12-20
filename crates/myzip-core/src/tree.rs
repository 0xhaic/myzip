use crate::models::{
    ArchiveEntry, ExtractConflict, ExtractMode, SmartExtractDecision, SmartExtractReason,
    SortColumn, SortDirection,
};
use crate::security::{is_macos_junk, split_stem_and_ext, validate_entry_path};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// Node inside the virtual `ArchiveTree`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeNode {
    /// Normalized archive-relative path (`""` is virtual root).
    pub path: String,
    pub name: String,
    pub parent_path: String,
    pub is_dir: bool,
    /// Original archive entry, or `None` for synthesized implicit parent folders / root.
    pub entry: Option<ArchiveEntry>,
    /// Own file size or recursive sum of descendant file sizes for folders.
    pub total_size: u64,
    /// Own packed size or recursive sum of descendant packed sizes for folders.
    pub total_packed_size: u64,
    /// Recursive count of files inside this folder (`0` for file nodes).
    pub file_count: usize,
    /// Recursive count of subfolders inside this folder (`0` for file nodes).
    pub folder_count: usize,
    /// Direct child paths.
    pub children_paths: Vec<String>,
}

impl TreeNode {
    pub fn modified(&self) -> Option<&str> {
        self.entry.as_ref().and_then(|e| e.modified.as_deref())
    }

    pub fn is_encrypted(&self) -> bool {
        self.entry.as_ref().map(|e| e.encrypted).unwrap_or(false)
    }

    pub fn is_symlink(&self) -> bool {
        self.entry.as_ref().map(|e| e.is_symlink).unwrap_or(false)
    }

    pub fn extension(&self) -> Option<&str> {
        self.entry.as_ref().and_then(|e| e.extension.as_deref())
    }

    pub fn method(&self) -> Option<&str> {
        self.entry.as_ref().and_then(|e| e.method.as_deref())
    }

    pub fn crc(&self) -> Option<&str> {
        self.entry.as_ref().and_then(|e| e.crc.as_deref())
    }

    /// Compression ratio (`packed / size`), or `None` if uncompressed size is 0.
    pub fn compression_ratio(&self) -> Option<f64> {
        if self.total_size == 0 {
            return None;
        }
        if self.is_dir {
            if self.total_packed_size == 0 {
                None
            } else {
                Some(self.total_packed_size as f64 / self.total_size as f64)
            }
        } else {
            self.entry.as_ref().and_then(|e| e.compression_ratio())
        }
    }
}

/// Flattened folder row for rendering a collapsible sidebar directory tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderTreeItem {
    pub path: String,
    pub name: String,
    pub parent_path: String,
    pub depth: usize,
    pub file_count: usize,
    pub folder_count: usize,
    pub total_size: u64,
    pub has_subfolders: bool,
}

/// Virtual directory hierarchy built from flat `ArchiveEntry` records.
#[derive(Debug, Clone, Default)]
pub struct ArchiveTree {
    nodes: HashMap<String, TreeNode>,
    root_children: Vec<String>,
    total_files: usize,
    total_folders: usize,
    total_size: u64,
    total_packed_size: u64,
}

impl ArchiveTree {
    /// Build a virtual directory tree from flat entries, synthesizing missing parent folders
    /// and recursively aggregating directory sizes and item counts.
    pub fn from_entries(entries: &[ArchiveEntry]) -> Self {
        let mut nodes: HashMap<String, TreeNode> = HashMap::new();
        let mut children_sets: HashMap<String, HashSet<String>> = HashMap::new();

        // Helper closure to ensure all ancestor folders exist for a given normalized path.
        let ensure_ancestors = |path: &str,
                                nodes: &mut HashMap<String, TreeNode>,
                                children_sets: &mut HashMap<String, HashSet<String>>| {
            let mut parts = path.split('/').filter(|s| !s.is_empty()).collect::<Vec<_>>();
            if parts.len() <= 1 {
                return;
            }
            parts.pop(); // remove leaf
            let mut accum = String::new();
            for part in parts {
                let parent = accum.clone();
                if !accum.is_empty() {
                    accum.push('/');
                }
                accum.push_str(part);

                nodes.entry(accum.clone()).or_insert_with(|| TreeNode {
                    path: accum.clone(),
                    name: part.to_string(),
                    parent_path: parent.clone(),
                    is_dir: true,
                    entry: None,
                    total_size: 0,
                    total_packed_size: 0,
                    file_count: 0,
                    folder_count: 0,
                    children_paths: Vec::new(),
                });
                children_sets
                    .entry(parent)
                    .or_default()
                    .insert(accum.clone());
            }
        };

        for entry in entries {
            let path = normalize_folder_key(&entry.path);
            if path.is_empty() {
                continue;
            }
            ensure_ancestors(&path, &mut nodes, &mut children_sets);

            let (parent_path, name) = match path.rsplit_once('/') {
                Some((p, n)) => (p.to_string(), n.to_string()),
                None => (String::new(), path.clone()),
            };

            children_sets
                .entry(parent_path.clone())
                .or_default()
                .insert(path.clone());

            match nodes.get_mut(&path) {
                Some(existing) => {
                    // Upgrade synthesized folder with actual entry metadata if present.
                    existing.entry = Some(entry.clone());
                    if entry.is_dir {
                        existing.is_dir = true;
                    } else if !existing.is_dir {
                        existing.total_size = entry.size;
                        existing.total_packed_size = entry.packed_size.unwrap_or(0);
                    }
                }
                None => {
                    nodes.insert(
                        path.clone(),
                        TreeNode {
                            path: path.clone(),
                            name,
                            parent_path,
                            is_dir: entry.is_dir,
                            entry: Some(entry.clone()),
                            total_size: if entry.is_dir { 0 } else { entry.size },
                            total_packed_size: if entry.is_dir {
                                0
                            } else {
                                entry.packed_size.unwrap_or(0)
                            },
                            file_count: 0,
                            folder_count: 0,
                            children_paths: Vec::new(),
                        },
                    );
                }
            }
        }

        // Attach sorted children lists.
        for (parent, set) in children_sets.iter() {
            let mut list: Vec<String> = set.iter().cloned().collect();
            list.sort_by_key(|a| a.to_ascii_lowercase());
            if let Some(parent_node) = nodes.get_mut(parent) {
                parent_node.children_paths = list;
            }
        }

        let mut root_children: Vec<String> = children_sets
            .remove("")
            .map(|s| s.into_iter().collect())
            .unwrap_or_default();
        root_children.sort_by_key(|a| a.to_ascii_lowercase());

        // Bottom-up aggregation: process directories from deepest path to shallowest.
        let mut dir_paths: Vec<String> = nodes
            .values()
            .filter(|n| n.is_dir)
            .map(|n| n.path.clone())
            .collect();
        dir_paths.sort_by(|a, b| {
            let da = a.matches('/').count();
            let db = b.matches('/').count();
            db.cmp(&da).then_with(|| a.cmp(b))
        });

        for dir_path in dir_paths {
            let child_paths = nodes
                .get(&dir_path)
                .map(|n| n.children_paths.clone())
                .unwrap_or_default();

            let mut sum_size = 0u64;
            let mut sum_packed = 0u64;
            let mut files = 0usize;
            let mut folders = 0usize;

            for cp in &child_paths {
                if let Some(child) = nodes.get(cp) {
                    sum_size = sum_size.saturating_add(child.total_size);
                    sum_packed = sum_packed.saturating_add(child.total_packed_size);
                    if child.is_dir {
                        folders += 1 + child.folder_count;
                        files += child.file_count;
                    } else {
                        files += 1;
                    }
                }
            }

            if let Some(dir_node) = nodes.get_mut(&dir_path) {
                dir_node.total_size = sum_size;
                dir_node.total_packed_size = sum_packed;
                dir_node.file_count = files;
                dir_node.folder_count = folders;
            }
        }

        // Compute root totals.
        let mut total_files = 0usize;
        let mut total_folders = 0usize;
        let mut total_size = 0u64;
        let mut total_packed_size = 0u64;
        for rc in &root_children {
            if let Some(node) = nodes.get(rc) {
                total_size = total_size.saturating_add(node.total_size);
                total_packed_size = total_packed_size.saturating_add(node.total_packed_size);
                if node.is_dir {
                    total_folders += 1 + node.folder_count;
                    total_files += node.file_count;
                } else {
                    total_files += 1;
                }
            }
        }

        Self {
            nodes,
            root_children,
            total_files,
            total_folders,
            total_size,
            total_packed_size,
        }
    }

    pub fn node(&self, path: &str) -> Option<&TreeNode> {
        let key = normalize_folder_key(path);
        self.nodes.get(&key)
    }

    pub fn total_files(&self) -> usize {
        self.total_files
    }

    pub fn total_folders(&self) -> usize {
        self.total_folders
    }

    pub fn total_size(&self) -> u64 {
        self.total_size
    }

    pub fn total_packed_size(&self) -> u64 {
        self.total_packed_size
    }

    pub fn top_level_nodes(&self) -> Vec<&TreeNode> {
        self.root_children
            .iter()
            .filter_map(|p| self.nodes.get(p))
            .collect()
    }

    /// Direct children of `folder_path` (`""` for archive root).
    pub fn children_of(&self, folder_path: &str) -> Vec<&TreeNode> {
        let key = normalize_folder_key(folder_path);
        if key.is_empty() {
            return self.top_level_nodes();
        }
        match self.nodes.get(&key) {
            Some(node) => node
                .children_paths
                .iter()
                .filter_map(|p| self.nodes.get(p))
                .collect(),
            None => Vec::new(),
        }
    }

    /// Direct children of `folder_path`, sorted according to column/direction.
    pub fn list_children_sorted(
        &self,
        folder_path: &str,
        sort_by: SortColumn,
        direction: SortDirection,
        dirs_first: bool,
    ) -> Vec<&TreeNode> {
        let mut items = self.children_of(folder_path);
        sort_nodes(&mut items, sort_by, direction, dirs_first);
        items
    }

    /// All nodes in the archive flattened (useful for Flat View mode).
    pub fn all_entries_flat(
        &self,
        sort_by: SortColumn,
        direction: SortDirection,
        dirs_first: bool,
    ) -> Vec<&TreeNode> {
        let mut items: Vec<&TreeNode> = self.nodes.values().collect();
        sort_nodes(&mut items, sort_by, direction, dirs_first);
        items
    }

    /// Case-insensitive search across all entries (matches file name or relative path).
    pub fn search(
        &self,
        query: &str,
        sort_by: SortColumn,
        direction: SortDirection,
    ) -> Vec<&TreeNode> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.all_entries_flat(sort_by, direction, true);
        }
        let mut items: Vec<&TreeNode> = self
            .nodes
            .values()
            .filter(|n| {
                n.name.to_ascii_lowercase().contains(&q)
                    || n.path.to_ascii_lowercase().contains(&q)
            })
            .collect();
        sort_nodes(&mut items, sort_by, direction, true);
        items
    }

    /// Pre-order traversal of all folders for rendering the sidebar tree.
    pub fn folder_tree(&self) -> Vec<FolderTreeItem> {
        let mut out = Vec::new();
        for rc in &self.root_children {
            self.collect_folders_recursive(rc, 0, &mut out);
        }
        out
    }

    fn collect_folders_recursive(&self, path: &str, depth: usize, out: &mut Vec<FolderTreeItem>) {
        let Some(node) = self.nodes.get(path) else {
            return;
        };
        if !node.is_dir {
            return;
        }
        let mut subdirs: Vec<&TreeNode> = node
            .children_paths
            .iter()
            .filter_map(|p| self.nodes.get(p))
            .filter(|n| n.is_dir)
            .collect();
        subdirs.sort_by_key(|a| a.name.to_ascii_lowercase());

        out.push(FolderTreeItem {
            path: node.path.clone(),
            name: node.name.clone(),
            parent_path: node.parent_path.clone(),
            depth,
            file_count: node.file_count,
            folder_count: node.folder_count,
            total_size: node.total_size,
            has_subfolders: !subdirs.is_empty(),
        });

        for sub in subdirs {
            self.collect_folders_recursive(&sub.path, depth + 1, out);
        }
    }

    /// Build breadcrumb segments `(display_name, full_path)` for a given folder path.
    pub fn breadcrumbs(folder_path: &str) -> Vec<(String, String)> {
        let key = normalize_folder_key(folder_path);
        if key.is_empty() {
            return Vec::new();
        }
        let mut crumbs = Vec::new();
        let mut accum = String::new();
        for part in key.split('/').filter(|s| !s.is_empty()) {
            if !accum.is_empty() {
                accum.push('/');
            }
            accum.push_str(part);
            crumbs.push((part.to_string(), accum.clone()));
        }
        crumbs
    }
}

fn normalize_folder_key(path: &str) -> String {
    let mut s = path.replace('\\', "/");
    while let Some(stripped) = s.strip_prefix('/') {
        s = stripped.to_string();
    }
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped.to_string();
    }
    while s.ends_with('/') {
        s.pop();
    }
    s
}

fn sort_nodes(
    items: &mut Vec<&TreeNode>,
    sort_by: SortColumn,
    direction: SortDirection,
    dirs_first: bool,
) {
    items.sort_by(|a, b| {
        if dirs_first && a.is_dir != b.is_dir {
            return if a.is_dir {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }

        let ord = match sort_by {
            SortColumn::Name => natural_cmp(&a.name, &b.name)
                .then_with(|| a.path.cmp(&b.path)),
            SortColumn::Size => a
                .total_size
                .cmp(&b.total_size)
                .then_with(|| natural_cmp(&a.name, &b.name)),
            SortColumn::PackedSize => a
                .total_packed_size
                .cmp(&b.total_packed_size)
                .then_with(|| natural_cmp(&a.name, &b.name)),
            SortColumn::Ratio => {
                let ra = a.compression_ratio().unwrap_or(-1.0);
                let rb = b.compression_ratio().unwrap_or(-1.0);
                ra.partial_cmp(&rb)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| natural_cmp(&a.name, &b.name))
            }
            SortColumn::Modified => a
                .modified()
                .unwrap_or("")
                .cmp(b.modified().unwrap_or(""))
                .then_with(|| natural_cmp(&a.name, &b.name)),
            SortColumn::Kind => {
                let ka = if a.is_dir {
                    ""
                } else {
                    a.extension().unwrap_or("")
                };
                let kb = if b.is_dir {
                    ""
                } else {
                    b.extension().unwrap_or("")
                };
                ka.cmp(kb).then_with(|| natural_cmp(&a.name, &b.name))
            }
        };

        match direction {
            SortDirection::Ascending => ord,
            SortDirection::Descending => ord.reverse(),
        }
    });
}

/// Case-insensitive natural string comparison (e.g. `file2.txt` < `file10.txt`).
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();

    loop {
        match (ia.peek(), ib.peek()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(&c) = ia.peek() {
                    if c.is_ascii_digit() {
                        na.push(c);
                        ia.next();
                    } else {
                        break;
                    }
                }
                let mut nb = String::new();
                while let Some(&c) = ib.peek() {
                    if c.is_ascii_digit() {
                        nb.push(c);
                        ib.next();
                    } else {
                        break;
                    }
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let num_ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if num_ord != Ordering::Equal {
                    return num_ord;
                }
            }
            (Some(_), Some(_)) => {
                let ca = ia.next().unwrap().to_ascii_lowercase();
                let cb = ib.next().unwrap().to_ascii_lowercase();
                if ca != cb {
                    return ca.cmp(&cb);
                }
            }
        }
    }
}

/// Extract clean archive stem stripping compound `.tar.*` extensions (e.g. `foo.tar.gz` -> `foo`).
pub fn archive_stem(archive_path: &Path) -> String {
    let file_name = archive_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("archive");
    let (stem, _) = split_stem_and_ext(file_name);
    if stem.is_empty() {
        "archive".to_string()
    } else {
        stem.to_string()
    }
}

/// Bandizip **Smart Extract planner**.
///
/// Rules for `ExtractMode::SmartAuto`:
/// - macOS metadata junk (`__MACOSX`, `.DS_Store`, `._*`) is ignored when counting top-level roots.
/// - Single root folder -> extract directly into `destination` (avoids double nesting!).
/// - Single root file or multiple top-level entries -> create `<archive_stem>` subfolder under `destination`.
/// - Empty archive -> extract directly to `destination`.
pub fn analyze_smart_extract(
    archive_path: &Path,
    entries: &[ArchiveEntry],
    destination: &Path,
    mode: ExtractMode,
) -> SmartExtractDecision {
    let stem = archive_stem(archive_path);

    match mode {
        ExtractMode::Direct => {
            return SmartExtractDecision {
                target_dir: destination.to_path_buf(),
                create_subfolder: false,
                subfolder_name: None,
                single_root_folder: None,
                reason: SmartExtractReason::ForcedDirect,
            };
        }
        ExtractMode::AlwaysCreateFolder => {
            return SmartExtractDecision {
                target_dir: destination.join(&stem),
                create_subfolder: true,
                subfolder_name: Some(stem),
                single_root_folder: None,
                reason: SmartExtractReason::ForcedAlwaysFolder,
            };
        }
        ExtractMode::SmartAuto => {}
    }

    // Track distinct top-level roots -> whether that root is a directory.
    let mut roots: BTreeMap<String, bool> = BTreeMap::new();

    for entry in entries {
        if is_macos_junk(&entry.path) {
            continue;
        }
        let cleaned = normalize_folder_key(&entry.path);
        if cleaned.is_empty() {
            continue;
        }
        match cleaned.split_once('/') {
            Some((root, _rest)) => {
                // Any nested child guarantees `root` is a directory.
                roots.insert(root.to_string(), true);
            }
            None => {
                roots
                    .entry(cleaned)
                    .and_modify(|is_dir| {
                        if entry.is_dir {
                            *is_dir = true;
                        }
                    })
                    .or_insert(entry.is_dir);
            }
        }
    }

    match roots.len() {
        0 => SmartExtractDecision {
            target_dir: destination.to_path_buf(),
            create_subfolder: false,
            subfolder_name: None,
            single_root_folder: None,
            reason: SmartExtractReason::EmptyArchive,
        },
        1 => {
            let (root_name, is_folder) = roots.into_iter().next().unwrap();
            if is_folder {
                SmartExtractDecision {
                    target_dir: destination.to_path_buf(),
                    create_subfolder: false,
                    subfolder_name: None,
                    single_root_folder: Some(root_name),
                    reason: SmartExtractReason::SingleRootFolder,
                }
            } else {
                SmartExtractDecision {
                    target_dir: destination.join(&stem),
                    create_subfolder: true,
                    subfolder_name: Some(stem),
                    single_root_folder: None,
                    reason: SmartExtractReason::SingleRootFile,
                }
            }
        }
        _ => SmartExtractDecision {
            target_dir: destination.join(&stem),
            create_subfolder: true,
            subfolder_name: Some(stem),
            single_root_folder: None,
            reason: SmartExtractReason::MultipleTopLevelEntries,
        },
    }
}

/// Pre-scan target extraction paths against disk to detect existing files or symlinks
/// before running extraction, so the UI can prompt the user to overwrite or skip.
pub fn detect_extract_conflicts(
    archive_path: &Path,
    entries: &[ArchiveEntry],
    dest_dir: &Path,
    mode: ExtractMode,
    selected_paths: Option<&[String]>,
    exclude_macos_junk: bool,
) -> (SmartExtractDecision, Vec<ExtractConflict>) {
    let decision = analyze_smart_extract(archive_path, entries, dest_dir, mode);

    let normalized_selection: Option<Vec<String>> = selected_paths.map(|paths| {
        paths
            .iter()
            .filter_map(|p| validate_entry_path(p).ok())
            .collect()
    });

    let mut seen: HashSet<String> = HashSet::new();
    let mut conflicts: Vec<ExtractConflict> = Vec::new();

    for entry in entries {
        if entry.is_dir {
            continue;
        }
        let Ok(rel_path) = validate_entry_path(&entry.path) else {
            continue;
        };
        if exclude_macos_junk && is_macos_junk(&rel_path) {
            continue;
        }
        if let Some(ref selected) = normalized_selection {
            let matched = selected.iter().any(|sel| {
                rel_path == *sel || rel_path.starts_with(&format!("{sel}/"))
            });
            if !matched {
                continue;
            }
        }
        if !seen.insert(rel_path.clone()) {
            continue;
        }

        let target_path = decision.target_dir.join(&rel_path);
        if let Ok(meta) = std::fs::symlink_metadata(&target_path) {
            conflicts.push(ExtractConflict {
                entry_path: rel_path,
                target_path,
                archive_size: entry.size,
                existing_size: meta.is_file().then_some(meta.len()),
            });
        }
    }

    conflicts.sort_by(|a, b| a.entry_path.cmp(&b.entry_path));
    (decision, conflicts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_entry(path: &str, is_dir: bool, size: u64, packed: Option<u64>) -> ArchiveEntry {
        let (parent_path, name) = match path.rsplit_once('/') {
            Some((p, n)) => (p.to_string(), n.to_string()),
            None => (String::new(), path.to_string()),
        };
        let ext = if is_dir {
            None
        } else {
            Path::new(&name)
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
        };
        ArchiveEntry {
            path: path.to_string(),
            name,
            parent_path,
            is_dir,
            is_symlink: false,
            symlink_target: None,
            hardlink_target: None,
            size,
            packed_size: packed,
            modified: Some("2026-12-20 00:00:00".to_string()),
            crc: None,
            attributes: None,
            method: None,
            encrypted: false,
            block: None,
            extension: ext,
        }
    }

    #[test]
    fn builds_implicit_parents_and_aggregates_counts() {
        let entries = vec![
            mk_entry("proj/src/main.rs", false, 500, Some(200)),
            mk_entry("proj/src/lib.rs", false, 300, Some(100)),
            mk_entry("proj/README.md", false, 200, Some(80)),
        ];
        let tree = ArchiveTree::from_entries(&entries);
        assert_eq!(tree.total_files(), 3);
        assert_eq!(tree.total_folders(), 2); // proj + proj/src
        assert_eq!(tree.total_size(), 1000);

        let proj = tree.node("proj").unwrap();
        assert!(proj.is_dir);
        assert_eq!(proj.total_size, 1000);
        assert_eq!(proj.total_packed_size, 380);
        assert_eq!(proj.file_count, 3);
        assert_eq!(proj.folder_count, 1);

        let folder_items = tree.folder_tree();
        assert_eq!(folder_items.len(), 2);
        assert_eq!(folder_items[0].path, "proj");
        assert_eq!(folder_items[0].depth, 0);
        assert_eq!(folder_items[1].path, "proj/src");
        assert_eq!(folder_items[1].depth, 1);
    }

    #[test]
    fn smart_extract_planner_handles_all_cases() {
        let dest = Path::new("/tmp/out");

        // Single root folder + macOS junk -> direct (no double nesting)
        let single_root = vec![
            mk_entry("MyApp/bin/app", false, 100, None),
            mk_entry("__MACOSX/MyApp/._app", false, 50, None),
            mk_entry(".DS_Store", false, 20, None),
        ];
        let dec = analyze_smart_extract(
            Path::new("/tmp/MyApp.zip"),
            &single_root,
            dest,
            ExtractMode::SmartAuto,
        );
        assert!(!dec.create_subfolder);
        assert_eq!(dec.target_dir, dest);
        assert_eq!(dec.single_root_folder.as_deref(), Some("MyApp"));
        assert_eq!(dec.reason, SmartExtractReason::SingleRootFolder);

        // Multiple top-level entries -> create archive_stem folder
        let multi = vec![
            mk_entry("a.txt", false, 10, None),
            mk_entry("b.txt", false, 20, None),
        ];
        let dec2 = analyze_smart_extract(
            Path::new("/tmp/bundle.tar.gz"),
            &multi,
            dest,
            ExtractMode::SmartAuto,
        );
        assert!(dec2.create_subfolder);
        assert_eq!(dec2.target_dir, dest.join("bundle"));
        assert_eq!(dec2.reason, SmartExtractReason::MultipleTopLevelEntries);

        // Single root file -> create archive_stem folder
        let single_file = vec![mk_entry("report.pdf", false, 1024, None)];
        let dec3 = analyze_smart_extract(
            Path::new("/tmp/report_pack.7z"),
            &single_file,
            dest,
            ExtractMode::SmartAuto,
        );
        assert!(dec3.create_subfolder);
        assert_eq!(dec3.target_dir, dest.join("report_pack"));
        assert_eq!(dec3.reason, SmartExtractReason::SingleRootFile);
    }

    #[test]
    fn detect_conflicts_single_root_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path();
        std::fs::create_dir_all(dest.join("MyApp/src")).unwrap();
        std::fs::write(dest.join("MyApp/README.md"), b"old readme").unwrap();
        std::fs::write(dest.join("MyApp/.DS_Store"), b"junk").unwrap();

        let entries = vec![
            mk_entry("MyApp", true, 0, None),
            mk_entry("MyApp/README.md", false, 256, None),
            mk_entry("MyApp/src/main.rs", false, 512, None),
            mk_entry("MyApp/.DS_Store", false, 16, None),
        ];

        let (dec, conflicts) = detect_extract_conflicts(
            Path::new("/tmp/MyApp.zip"),
            &entries,
            dest,
            ExtractMode::SmartAuto,
            None,
            true,
        );
        assert_eq!(dec.reason, SmartExtractReason::SingleRootFolder);
        assert_eq!(dec.target_dir, dest);
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].entry_path, "MyApp/README.md");
        assert_eq!(conflicts[0].target_path, dest.join("MyApp/README.md"));
        assert_eq!(conflicts[0].archive_size, 256);
        assert_eq!(conflicts[0].existing_size, Some(10));

        // Selected subset excluding conflicting file -> no conflicts
        let sel = vec!["MyApp/src".to_string()];
        let (_, sel_conflicts) = detect_extract_conflicts(
            Path::new("/tmp/MyApp.zip"),
            &entries,
            dest,
            ExtractMode::SmartAuto,
            Some(&sel),
            true,
        );
        assert!(sel_conflicts.is_empty());

        // Unsafe entry paths are safely ignored during conflict pre-scan
        let unsafe_entries = vec![mk_entry("../outside.txt", false, 8, None)];
        let (_, unsafe_conflicts) = detect_extract_conflicts(
            Path::new("/tmp/evil.zip"),
            &unsafe_entries,
            dest,
            ExtractMode::Direct,
            None,
            true,
        );
        assert!(unsafe_conflicts.is_empty());
    }

    #[test]
    fn detect_conflicts_multi_root_subfolder() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path();
        std::fs::create_dir_all(dest.join("bundle/sub")).unwrap();
        std::fs::write(dest.join("bundle/b.txt"), b"12345").unwrap();
        std::fs::write(dest.join("bundle/sub/a.txt"), b"xy").unwrap();

        let entries = vec![
            mk_entry("b.txt", false, 100, None),
            mk_entry("sub/a.txt", false, 200, None),
            mk_entry("c.txt", false, 300, None),
        ];

        let (dec, conflicts) = detect_extract_conflicts(
            Path::new("/tmp/bundle.tar.gz"),
            &entries,
            dest,
            ExtractMode::SmartAuto,
            None,
            true,
        );
        assert_eq!(dec.reason, SmartExtractReason::MultipleTopLevelEntries);
        assert_eq!(dec.target_dir, dest.join("bundle"));
        assert_eq!(conflicts.len(), 2);
        // Sorted by entry_path
        assert_eq!(conflicts[0].entry_path, "b.txt");
        assert_eq!(conflicts[0].existing_size, Some(5));
        assert_eq!(conflicts[1].entry_path, "sub/a.txt");
        assert_eq!(conflicts[1].existing_size, Some(2));
    }

    #[test]
    fn detect_conflicts_none_when_clean() {
        let tmp = tempfile::tempdir().unwrap();
        let entries = vec![
            mk_entry("a.txt", false, 10, None),
            mk_entry("b.txt", false, 20, None),
        ];
        let (dec, conflicts) = detect_extract_conflicts(
            Path::new("/tmp/fresh.7z"),
            &entries,
            tmp.path(),
            ExtractMode::SmartAuto,
            None,
            true,
        );
        assert!(dec.create_subfolder);
        assert!(conflicts.is_empty());
    }
}
