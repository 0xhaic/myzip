//! `myzip-core`: Official 7-Zip (`7zz`) backed archive engine and domain library for MyZip.

pub mod engine;
pub mod models;
pub mod ops;
pub mod parser;
pub mod security;
pub mod tree;

pub use engine::{CommandOutput, SevenZipEngine};
pub use models::{
    ArchiveEntry, ArchiveError, ArchiveFormat, ArchiveInfo, ArchiveListing, CancelToken,
    CompressOptions, CompressionLevel, ConflictPolicy, EngineVersionInfo, ExtractConflict,
    ExtractMode, ExtractOptions, ExtractResult, PreviewResult, ProgressEvent, ProgressPhase,
    SmartExtractDecision, SmartExtractReason, SortColumn, SortDirection, TestResult,
};
pub use ops::{
    add_entries, create_archive, delete_entries, extract_archive, extract_entry_for_preview,
    list_archive, test_archive, ArchiveService, DEFAULT_PREVIEW_MAX_BYTES,
};
pub use tree::{
    analyze_smart_extract, archive_stem, detect_extract_conflicts, ArchiveTree, FolderTreeItem,
    TreeNode,
};
