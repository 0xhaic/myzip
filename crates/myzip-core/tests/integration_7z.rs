use myzip_core::models::{
    ArchiveError, ArchiveFormat, CancelToken, CompressOptions, CompressionLevel, ConflictPolicy,
    ExtractMode, ExtractOptions, ProgressEvent, SmartExtractReason, SortColumn, SortDirection,
};
use myzip_core::ops::{
    add_entries, create_archive, delete_entries, extract_archive, extract_entry_for_preview,
    list_archive, test_archive, ArchiveService,
};
use myzip_core::tree::ArchiveTree;
use myzip_core::SevenZipEngine;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

fn discover_engine() -> SevenZipEngine {
    SevenZipEngine::discover().expect("should discover vendor/7z/7zz")
}

fn pseudo_random_bytes(len: usize, mut seed: u64) -> Vec<u8> {
    let mut buf = Vec::with_capacity(len);
    for _ in 0..len {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        buf.push((seed >> 33) as u8);
    }
    buf
}

/// Build a minimal valid ZIP file in memory with arbitrary raw entry names (for Zip Slip testing).
fn build_raw_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for (name, data) in entries {
        let local_offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = data.len() as u32;

        // Local file header
        out.extend_from_slice(&0x04034b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // store
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central_dir.extend_from_slice(&0x02014b50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // store
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // time
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central_dir.len() as u32;
    out.extend_from_slice(&central_dir);

    // End of central directory
    out.extend_from_slice(&0x06054b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Write a single POSIX ustar link header block (512 bytes) + 1024 zero trailer bytes.
/// `typeflag`: `b'2'` for symlink, `b'1'` for hard link.
fn build_raw_tar_link(entry_name: &str, link_target: &str, typeflag: u8) -> Vec<u8> {
    let mut header = [0u8; 512];
    header[..entry_name.len()].copy_from_slice(entry_name.as_bytes());
    header[100..108].copy_from_slice(b"0000777\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(b"00000000000\0");
    header[136..148].copy_from_slice(b"15210000000\0");
    header[148..156].fill(b' ');
    header[156] = typeflag;
    header[157..157 + link_target.len()].copy_from_slice(link_target.as_bytes());
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");

    let chksum: u32 = header.iter().map(|&b| b as u32).sum();
    let chksum_str = format!("{chksum:06o}\0 ");
    header[148..156].copy_from_slice(chksum_str.as_bytes());

    let mut tar = Vec::with_capacity(1536);
    tar.extend_from_slice(&header);
    tar.extend_from_slice(&[0u8; 1024]);
    tar
}

fn build_raw_tar_symlink(entry_name: &str, link_target: &str) -> Vec<u8> {
    build_raw_tar_link(entry_name, link_target, b'2')
}

fn build_raw_tar_hardlink(entry_name: &str, link_target: &str) -> Vec<u8> {
    build_raw_tar_link(entry_name, link_target, b'1')
}

#[test]
fn discovers_vendor_7zz_26_06() {
    let engine = discover_engine();
    let v = engine.version();
    assert_eq!(v.version, "26.06", "unexpected banner: {}", v.raw_banner);
    assert_eq!(v.arch.as_deref(), Some("arm64"));
    assert!(v.binary_path.exists());
}

#[test]
fn create_list_tree_test_extract_7z_and_zip() {
    let engine = discover_engine();
    let service = ArchiveService::new(Arc::new(engine.clone()));
    let tmp = TempDir::new().unwrap();

    let src_dir = tmp.path().join("project");
    fs::create_dir_all(src_dir.join("src")).unwrap();
    fs::write(src_dir.join("README.md"), "# MyZip\n你好世界\n").unwrap();
    fs::write(src_dir.join("src/main.rs"), "fn main() { println!(\"ok\"); }\n").unwrap();
    fs::write(src_dir.join(".DS_Store"), b"junk").unwrap();
    fs::write(src_dir.join("._README.md"), b"appledouble").unwrap();

    // 1. Create .7z excluding macOS junk
    let archive_7z = tmp.path().join("project.7z");
    let mut progress_events: Vec<ProgressEvent> = Vec::new();
    let mut cb = |ev: ProgressEvent| progress_events.push(ev);

    let opts = CompressOptions {
        format: ArchiveFormat::SevenZ,
        level: CompressionLevel::Normal,
        exclude_macos_junk: true,
        ..Default::default()
    };
    let created = service
        .create_archive(std::slice::from_ref(&src_dir), &archive_7z, &opts, Some(&mut cb), None)
        .unwrap();
    assert_eq!(created, archive_7z);
    assert!(archive_7z.exists());
    assert!(!progress_events.is_empty());

    // 2. List & verify tree + macOS junk excluded
    let listing = service.list_archive(&archive_7z, None).unwrap();
    assert_eq!(listing.info.format, ArchiveFormat::SevenZ);
    assert_eq!(listing.info.file_count, 2);
    assert!(listing.entries.iter().all(|e| !e.name.contains("DS_Store") && !e.name.starts_with("._")));

    let tree = ArchiveTree::from_entries(&listing.entries);
    assert_eq!(tree.total_files(), 2);
    assert_eq!(tree.folder_tree().len(), 2); // project, project/src
    let sorted = tree.list_children_sorted("project", SortColumn::Name, SortDirection::Ascending, true);
    assert_eq!(sorted.len(), 2);
    assert_eq!(sorted[0].name, "src"); // dirs first
    assert_eq!(sorted[1].name, "README.md");

    let hits = tree.search("main", SortColumn::Name, SortDirection::Ascending);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "project/src/main.rs");

    // 3. Test integrity
    let test_res = service.test_archive(&archive_7z, None, None, None).unwrap();
    assert!(test_res.ok, "test failed: {:?}", test_res);
    assert_eq!(test_res.tested_files, 2);

    // 4. Smart extract single-root folder -> NO double nesting!
    let out_dir = tmp.path().join("extract_7z");
    let ext_res = service
        .extract_archive(&archive_7z, &ExtractOptions::smart_to(&out_dir), None, None)
        .unwrap();
    assert!(ext_res.created_subfolder.is_none());
    assert_eq!(ext_res.output_dir, out_dir.join("project"));
    assert_eq!(
        ext_res.smart_decision.unwrap().reason,
        SmartExtractReason::SingleRootFolder
    );
    assert!(out_dir.join("project/src/main.rs").exists());
    assert!(!out_dir.join("project/project").exists());

    // 5. Create encrypted .zip with AES-256 and test password handling
    let archive_zip = tmp.path().join("secret.zip");
    let zip_opts = CompressOptions {
        format: ArchiveFormat::Zip,
        level: CompressionLevel::Fast,
        password: Some("ZipPass#42".to_string()),
        use_aes256: true,
        exclude_macos_junk: true,
        ..Default::default()
    };
    create_archive(&engine, &[src_dir], &archive_zip, &zip_opts, None, None).unwrap();

    // Listing zip works without password (headers unencrypted), entries flagged encrypted
    let zip_listing = list_archive(&engine, &archive_zip, None).unwrap();
    assert_eq!(zip_listing.info.format, ArchiveFormat::Zip);
    assert!(zip_listing.info.is_encrypted);

    // Extracting with wrong password fails with WrongPassword and never leaks password
    let mut bad_ext = ExtractOptions::smart_to(tmp.path().join("zip_bad"));
    bad_ext.password = Some("WrongPass999".to_string());
    let err = extract_archive(&engine, &archive_zip, &bad_ext, None, None).unwrap_err();
    assert!(matches!(err, ArchiveError::WrongPassword), "got: {err:?}");
    assert!(!format!("{err}").contains("WrongPass999"));

    // Extracting with correct password succeeds
    let mut good_ext = ExtractOptions::smart_to(tmp.path().join("zip_good"));
    good_ext.password = Some("ZipPass#42".to_string());
    let good_res = extract_archive(&engine, &archive_zip, &good_ext, None, None).unwrap();
    assert!(good_res.output_dir.join("README.md").exists());
}

#[test]
fn compound_tar_gz_and_tar_xz_roundtrip() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    let f1 = tmp.path().join("alpha.txt");
    let f2 = tmp.path().join("beta.txt");
    fs::write(&f1, "alpha content").unwrap();
    fs::write(&f2, "beta content").unwrap();

    for (filename, format) in [
        ("bundle.tar.gz", ArchiveFormat::TarGz),
        ("bundle.tar.xz", ArchiveFormat::TarXz),
        ("bundle.tar.bz2", ArchiveFormat::TarBz2),
    ] {
        let out_archive = tmp.path().join(filename);
        let opts = CompressOptions {
            format: format.clone(),
            level: CompressionLevel::Fast,
            ..Default::default()
        };
        create_archive(&engine, &[f1.clone(), f2.clone()], &out_archive, &opts, None, None)
            .unwrap();

        let listing = list_archive(&engine, &out_archive, None).unwrap();
        assert_eq!(listing.info.format, format);
        assert!(listing.info.is_compound_tar);
        assert_eq!(listing.info.file_count, 2);
        let names: Vec<&str> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"alpha.txt"), "names={names:?}");
        assert!(names.contains(&"beta.txt"), "names={names:?}");

        let test_res = test_archive(&engine, &out_archive, None, None, None).unwrap();
        assert!(test_res.ok, "test failed for {filename}: {test_res:?}");

        // Multiple root files -> Smart Extract creates `bundle/` subfolder (stripping `.tar.gz`!)
        let dest = tmp.path().join(format!("out_{}", format.extension().replace('.', "_")));
        let ext = extract_archive(&engine, &out_archive, &ExtractOptions::smart_to(&dest), None, None)
            .unwrap();
        assert_eq!(ext.output_dir, dest.join("bundle"));
        assert_eq!(
            ext.smart_decision.unwrap().reason,
            SmartExtractReason::MultipleTopLevelEntries
        );
        assert_eq!(fs::read_to_string(dest.join("bundle/alpha.txt")).unwrap(), "alpha content");
        assert_eq!(fs::read_to_string(dest.join("bundle/beta.txt")).unwrap(), "beta content");

        // Quick preview directly from compound tar archive
        let prev = extract_entry_for_preview(&engine, &out_archive, "alpha.txt", None, None, None)
            .unwrap();
        assert!(prev.is_text);
        assert_eq!(prev.text_preview.as_deref(), Some("alpha content"));
    }
}

#[test]
fn encrypted_7z_headers_mhe_and_wrong_password() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    let file = tmp.path().join("vault.txt");
    fs::write(&file, "top secret payload").unwrap();

    let archive = tmp.path().join("vault.7z");
    let opts = CompressOptions {
        format: ArchiveFormat::SevenZ,
        level: CompressionLevel::Normal,
        password: Some("UltraSecret!2026".to_string()),
        encrypt_headers: true,
        ..Default::default()
    };
    create_archive(&engine, &[file], &archive, &opts, None, None).unwrap();

    // Without password -> EncryptedHeaderNeedsPassword
    let err_no_pw = list_archive(&engine, &archive, None).unwrap_err();
    assert!(
        matches!(err_no_pw, ArchiveError::EncryptedHeaderNeedsPassword),
        "expected EncryptedHeaderNeedsPassword, got {err_no_pw:?}"
    );

    // Wrong password -> WrongPassword (and never leaks the candidate password)
    let err_wrong_pw = list_archive(&engine, &archive, Some("bad_pw_leak_check")).unwrap_err();
    assert!(
        matches!(err_wrong_pw, ArchiveError::WrongPassword),
        "expected WrongPassword, got {err_wrong_pw:?}"
    );
    assert!(!format!("{err_wrong_pw}").contains("bad_pw_leak_check"));

    // Correct password -> succeeds and marks headers_encrypted
    let listing = list_archive(&engine, &archive, Some("UltraSecret!2026")).unwrap();
    assert!(listing.info.headers_encrypted);
    assert!(listing.info.is_encrypted);
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].name, "vault.txt");

    // Extract single root file -> Smart Extract creates `vault/` subfolder
    let dest = tmp.path().join("vault_out");
    let mut ext_opts = ExtractOptions::smart_to(&dest);
    ext_opts.password = Some("UltraSecret!2026".to_string());
    let ext = extract_archive(&engine, &archive, &ext_opts, None, None).unwrap();
    assert_eq!(
        ext.smart_decision.unwrap().reason,
        SmartExtractReason::SingleRootFile
    );
    assert_eq!(ext.output_dir, dest.join("vault"));
    assert_eq!(
        fs::read_to_string(dest.join("vault/vault.txt")).unwrap(),
        "top secret payload"
    );
}

#[test]
fn add_delete_and_selected_extract_with_conflict_policies() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    let f1 = tmp.path().join("one.txt");
    let f2 = tmp.path().join("two.txt");
    let sub = tmp.path().join("extra");
    fs::create_dir_all(&sub).unwrap();
    fs::write(&f1, "v1").unwrap();
    fs::write(&f2, "two").unwrap();
    fs::write(sub.join("deep.txt"), "deep").unwrap();

    let archive = tmp.path().join("mutable.7z");
    create_archive(&engine, std::slice::from_ref(&f1), &archive, &CompressOptions::default(), None, None)
        .unwrap();
    assert_eq!(list_archive(&engine, &archive, None).unwrap().info.file_count, 1);

    // Add second file and folder
    add_entries(&engine, &archive, &[f2, sub], None, true, None, None).unwrap();
    let after_add = list_archive(&engine, &archive, None).unwrap();
    assert_eq!(after_add.info.file_count, 3);

    // Selected extraction of `extra` folder only
    let sel_dest = tmp.path().join("sel_out");
    let mut sel_opts = ExtractOptions::smart_to(&sel_dest);
    sel_opts.mode = ExtractMode::Direct;
    sel_opts.selected_paths = Some(vec!["extra".to_string()]);
    extract_archive(&engine, &archive, &sel_opts, None, None).unwrap();
    assert!(sel_dest.join("extra/deep.txt").exists());
    assert!(!sel_dest.join("one.txt").exists());

    // Conflict policy Skip & AutoRename
    let conf_dest = tmp.path().join("conflict");
    fs::create_dir_all(&conf_dest).unwrap();
    fs::write(conf_dest.join("one.txt"), "existing").unwrap();

    let mut skip_opts = ExtractOptions::smart_to(&conf_dest);
    skip_opts.mode = ExtractMode::Direct;
    skip_opts.conflict_policy = ConflictPolicy::Skip;
    skip_opts.selected_paths = Some(vec!["one.txt".to_string()]);
    extract_archive(&engine, &archive, &skip_opts, None, None).unwrap();
    assert_eq!(fs::read_to_string(conf_dest.join("one.txt")).unwrap(), "existing");

    let mut rename_opts = ExtractOptions::smart_to(&conf_dest);
    rename_opts.mode = ExtractMode::Direct;
    rename_opts.conflict_policy = ConflictPolicy::AutoRename;
    rename_opts.selected_paths = Some(vec!["one.txt".to_string()]);
    extract_archive(&engine, &archive, &rename_opts, None, None).unwrap();
    assert_eq!(fs::read_to_string(conf_dest.join("one.txt")).unwrap(), "existing");
    assert!(conf_dest.join("one_1.txt").exists());

    // Delete folder `extra` and file `two.txt`
    delete_entries(
        &engine,
        &archive,
        &["extra".to_string(), "two.txt".to_string()],
        None,
        None,
        None,
    )
    .unwrap();
    let after_del = list_archive(&engine, &archive, None).unwrap();
    assert_eq!(after_del.info.file_count, 1);
    assert_eq!(after_del.entries[0].path, "one.txt");
}

#[test]
fn detects_corrupted_archive() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    let payload = tmp.path().join("data.bin");
    fs::write(&payload, pseudo_random_bytes(32 * 1024, 99)).unwrap();

    let archive = tmp.path().join("corrupt.7z");
    create_archive(&engine, &[payload], &archive, &CompressOptions::default(), None, None).unwrap();

    // Corrupt compressed stream bytes inside the 7z payload
    let mut bytes = fs::read(&archive).unwrap();
    let mid = bytes.len() / 2;
    for b in &mut bytes[mid..mid + 128] {
        *b ^= 0xFF;
    }
    fs::write(&archive, &bytes).unwrap();

    let test_res = test_archive(&engine, &archive, None, None, None).unwrap();
    assert!(!test_res.ok, "corrupted archive should fail test_archive");
    assert!(!test_res.errors.is_empty());

    let ext_err = extract_archive(
        &engine,
        &archive,
        &ExtractOptions::smart_to(tmp.path().join("corrupt_out")),
        None,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(ext_err, ArchiveError::CorruptedArchive(_)),
        "expected CorruptedArchive, got {ext_err:?}"
    );
}

#[test]
fn rejects_zip_slip_and_escaping_symlink_before_extraction() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    // 1. Crafted ZIP with `../evil.txt`
    let evil_zip = tmp.path().join("zipslip.zip");
    let zip_bytes = build_raw_zip(&[("../evil.txt", b"pwned")]);
    fs::write(&evil_zip, zip_bytes).unwrap();

    let out_dir = tmp.path().join("safe_dest");
    fs::create_dir_all(&out_dir).unwrap();
    let err = extract_archive(&engine, &evil_zip, &ExtractOptions::smart_to(&out_dir), None, None)
        .unwrap_err();
    assert!(matches!(err, ArchiveError::UnsafePath { .. }), "got: {err:?}");
    assert!(!tmp.path().join("evil.txt").exists());

    // 2. Crafted TAR with symlink escaping extraction root (`sub/link -> ../../../etc/passwd`)
    let evil_tar = tmp.path().join("symlinks.tar");
    let tar_bytes = build_raw_tar_symlink("sub/escape_link", "../../../etc/passwd");
    fs::write(&evil_tar, tar_bytes).unwrap();

    let err2 = extract_archive(&engine, &evil_tar, &ExtractOptions::smart_to(&out_dir), None, None)
        .unwrap_err();
    assert!(matches!(err2, ArchiveError::UnsafePath { .. }), "got: {err2:?}");
}

#[test]
fn quick_preview_text_binary_and_size_cap() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    let txt = tmp.path().join("notes.txt");
    let bin = tmp.path().join("blob.bin");
    fs::write(&txt, "Hello Bandizip preview!\nLine 2\n").unwrap();
    let mut bin_data = vec![0u8, 1, 2, 3, 0, 255];
    bin_data.extend_from_slice(&[42u8; 2048]);
    fs::write(&bin, &bin_data).unwrap();

    let archive = tmp.path().join("preview.7z");
    create_archive(&engine, &[txt, bin], &archive, &CompressOptions::default(), None, None)
        .unwrap();

    let text_prev = extract_entry_for_preview(&engine, &archive, "notes.txt", None, None, None)
        .unwrap();
    assert!(text_prev.is_text);
    assert!(!text_prev.truncated);
    assert!(text_prev.temp_file.exists());
    assert_eq!(
        text_prev.text_preview.as_deref(),
        Some("Hello Bandizip preview!\nLine 2\n")
    );

    let bin_prev = extract_entry_for_preview(&engine, &archive, "blob.bin", None, None, None)
        .unwrap();
    assert!(!bin_prev.is_text);
    assert!(bin_prev.text_preview.is_none());
    assert!(bin_prev.temp_file.exists());

    // Size cap enforcement
    let too_big = extract_entry_for_preview(&engine, &archive, "blob.bin", None, Some(512), None)
        .unwrap_err();
    assert!(
        matches!(too_big, ArchiveError::EntryTooLarge { .. }),
        "expected EntryTooLarge, got {too_big:?}"
    );
}

#[test]
fn split_volumes_create_and_list() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    let big_file = tmp.path().join("random.bin");
    fs::write(&big_file, pseudo_random_bytes(350 * 1024, 7)).unwrap();

    let out_base = tmp.path().join("split.7z");
    let opts = CompressOptions {
        format: ArchiveFormat::SevenZ,
        level: CompressionLevel::Store,
        split_volume: Some("100k".to_string()),
        ..Default::default()
    };
    let first_vol = create_archive(&engine, &[big_file], &out_base, &opts, None, None).unwrap();
    assert!(first_vol.to_string_lossy().ends_with(".7z.001"));
    assert!(tmp.path().join("split.7z.001").exists());
    assert!(tmp.path().join("split.7z.002").exists());

    let listing = list_archive(&engine, &first_vol, None).unwrap();
    assert_eq!(listing.info.file_count, 1);
    assert_eq!(listing.entries[0].name, "random.bin");
}

#[test]
fn cancellation_stops_running_7z_cleanly() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    // Pre-cancelled token returns immediately
    let pre = CancelToken::new();
    pre.cancel();
    let dummy_file = tmp.path().join("small.txt");
    fs::write(&dummy_file, "hi").unwrap();
    let err = create_archive(
        &engine,
        &[dummy_file],
        &tmp.path().join("never.7z"),
        &CompressOptions::default(),
        None,
        Some(&pre),
    )
    .unwrap_err();
    assert!(matches!(err, ArchiveError::Cancelled));

    // Mid-flight cancellation while compressing 24 MiB incompressible data at Ultra (-mx9)
    let heavy_file = tmp.path().join("heavy.bin");
    let mut f = fs::File::create(&heavy_file).unwrap();
    let chunk = pseudo_random_bytes(1024 * 1024, 12345);
    for i in 0..24u8 {
        let mut modified = chunk.clone();
        modified[0] = i;
        modified[1023] = i.wrapping_mul(37);
        f.write_all(&modified).unwrap();
    }
    drop(f);

    let flag = Arc::new(AtomicBool::new(false));
    let cancel_token = CancelToken::from(Arc::clone(&flag));
    let flag_clone = Arc::clone(&flag);

    let cancel_thread = thread::spawn(move || {
        thread::sleep(Duration::from_millis(120));
        flag_clone.store(true, Ordering::SeqCst);
    });

    let started = Instant::now();
    let out_archive = tmp.path().join("cancelled.7z");
    let opts = CompressOptions {
        format: ArchiveFormat::SevenZ,
        level: CompressionLevel::Ultra,
        threads: Some(1),
        ..Default::default()
    };
    let res = create_archive(
        &engine,
        &[heavy_file],
        &out_archive,
        &opts,
        None,
        Some(&cancel_token),
    );
    cancel_thread.join().unwrap();

    let elapsed = started.elapsed();
    assert!(
        matches!(res, Err(ArchiveError::Cancelled)),
        "expected Cancelled, got {res:?} in {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "cancellation took too long: {elapsed:?}"
    );
    assert!(
        !Path::new(&out_archive).exists(),
        "partial output archive should be cleaned up after cancellation"
    );
}

#[test]
fn regression_preview_rejects_nested_relative_symlink_and_hardlinks() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    // Deep relative symlink whose depth passes path-preserving symlink check,
    // but would escape preview_dir if extracted flat via `7zz e`.
    let rel_sym_tar = tmp.path().join("deep_rel_sym.tar");
    let tar_bytes = build_raw_tar_symlink(
        "a/b/c/d/e/f/rel_sym",
        "../../../../../etc/passwd",
    );
    fs::write(&rel_sym_tar, tar_bytes).unwrap();

    let prev_err = extract_entry_for_preview(
        &engine,
        &rel_sym_tar,
        "a/b/c/d/e/f/rel_sym",
        None,
        None,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(prev_err, ArchiveError::UnsafePath { .. }),
        "expected UnsafePath on symlink preview, got {prev_err:?}"
    );

    // TAR hard link targeting `/etc/passwd` must be parsed and rejected on both extract and preview.
    let hardlink_tar = tmp.path().join("evil_hardlink.tar");
    fs::write(&hardlink_tar, build_raw_tar_hardlink(" innoc.txt".trim(), "/etc/passwd")).unwrap();

    let listing = list_archive(&engine, &hardlink_tar, None).unwrap();
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(
        listing.entries[0].hardlink_target.as_deref(),
        Some("/etc/passwd")
    );

    let ext_err = extract_archive(
        &engine,
        &hardlink_tar,
        &ExtractOptions::smart_to(tmp.path().join("hl_out")),
        None,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(ext_err, ArchiveError::UnsafePath { .. }),
        "expected UnsafePath on TAR hard link extract, got {ext_err:?}"
    );

    let hl_prev_err =
        extract_entry_for_preview(&engine, &hardlink_tar, "innoc.txt", None, None, None)
            .unwrap_err();
    assert!(
        matches!(hl_prev_err, ArchiveError::UnsafePath { .. }),
        "expected UnsafePath on TAR hard link preview, got {hl_prev_err:?}"
    );
}

#[test]
fn regression_debug_redacts_passwords_and_add_entries_detects_mhe() {
    let mut ext_opts = ExtractOptions::smart_to("/tmp/out");
    ext_opts.password = Some("SuperSecretExtractPw".to_string());
    let ext_dbg = format!("{ext_opts:?}");
    assert!(!ext_dbg.contains("SuperSecretExtractPw"));
    assert!(ext_dbg.contains("***"));

    let comp_opts = CompressOptions {
        password: Some("SuperSecretCompressPw".to_string()),
        ..Default::default()
    };
    let comp_dbg = format!("{comp_opts:?}");
    assert!(!comp_dbg.contains("SuperSecretCompressPw"));
    assert!(comp_dbg.contains("***"));

    // add_entries on `-mhe=on` archive without password must return EncryptedHeaderNeedsPassword
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();
    let f1 = tmp.path().join("a.txt");
    let f2 = tmp.path().join("b.txt");
    fs::write(&f1, "a").unwrap();
    fs::write(&f2, "b").unwrap();

    let archive = tmp.path().join("mhe_add.7z");
    let opts = CompressOptions {
        format: ArchiveFormat::SevenZ,
        password: Some("MhePass!1".to_string()),
        encrypt_headers: true,
        ..Default::default()
    };
    create_archive(&engine, std::slice::from_ref(&f1), &archive, &opts, None, None).unwrap();

    let err_none = add_entries(&engine, &archive, std::slice::from_ref(&f2), None, true, None, None)
        .unwrap_err();
    assert!(
        matches!(err_none, ArchiveError::EncryptedHeaderNeedsPassword),
        "expected EncryptedHeaderNeedsPassword, got {err_none:?}"
    );

    let err_wrong = add_entries(
        &engine,
        &archive,
        std::slice::from_ref(&f2),
        Some("WrongPass!"),
        true,
        None,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err_wrong, ArchiveError::WrongPassword),
        "expected WrongPassword, got {err_wrong:?}"
    );

    // With correct password it succeeds
    add_entries(
        &engine,
        &archive,
        std::slice::from_ref(&f2),
        Some("MhePass!1"),
        true,
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        list_archive(&engine, &archive, Some("MhePass!1"))
            .unwrap()
            .info
            .file_count,
        2
    );
}

#[test]
fn regression_cleanup_on_failure_and_split_volume_stem_and_overwrite() {
    let engine = discover_engine();
    let tmp = TempDir::new().unwrap();

    // 1. Wrong password on encrypted zip (single file -> SmartAuto creates subfolder)
    // must clean up the newly created subfolder on failure.
    let solo = tmp.path().join("unique_locked_preview_probe.txt");
    fs::write(&solo, "classified").unwrap();
    let enc_zip = tmp.path().join("locked_pack.zip");
    let zip_opts = CompressOptions {
        format: ArchiveFormat::Zip,
        password: Some("RightPass".to_string()),
        use_aes256: true,
        ..Default::default()
    };
    create_archive(&engine, std::slice::from_ref(&solo), &enc_zip, &zip_opts, None, None).unwrap();

    let dest = tmp.path().join("fail_clean");
    fs::create_dir_all(&dest).unwrap();
    let mut bad_ext = ExtractOptions::smart_to(&dest);
    bad_ext.password = Some("WrongPass".to_string());
    let err = extract_archive(&engine, &enc_zip, &bad_ext, None, None).unwrap_err();
    assert!(matches!(err, ArchiveError::WrongPassword));
    assert!(
        !dest.join("locked_pack").exists(),
        "newly created subfolder should be removed after failed extraction"
    );

    // Preview failure with wrong password must clean up its temp directory (no leftover file/dir)
    let prev_err = extract_entry_for_preview(
        &engine,
        &enc_zip,
        "unique_locked_preview_probe.txt",
        Some("WrongPass"),
        None,
        None,
    )
    .unwrap_err();
    assert!(matches!(prev_err, ArchiveError::WrongPassword));
    let preview_root = std::env::temp_dir().join("myzip-preview");
    if let Ok(dirs) = fs::read_dir(&preview_root) {
        for entry in dirs.flatten() {
            assert!(
                !entry.path().join("unique_locked_preview_probe.txt").exists(),
                "failed preview leaked temp directory: {}",
                entry.path().display()
            );
        }
    }

    // 2. Split volume stem (`backup.7z.001` -> `backup/`, NOT `backup.7z/`) + overwrite stale volumes
    let big_file = tmp.path().join("payload.bin");
    fs::write(&big_file, pseudo_random_bytes(350 * 1024, 17)).unwrap();
    let split_base = tmp.path().join("backup.7z");
    let split_opts = CompressOptions {
        format: ArchiveFormat::SevenZ,
        level: CompressionLevel::Store,
        split_volume: Some("100k".to_string()),
        ..Default::default()
    };
    let vol1 = create_archive(&engine, std::slice::from_ref(&big_file), &split_base, &split_opts, None, None)
        .unwrap();
    assert_eq!(ArchiveFormat::from_path(&vol1), ArchiveFormat::SevenZ);
    assert!(tmp.path().join("backup.7z.004").exists());

    let split_out = tmp.path().join("split_extract");
    let res = extract_archive(&engine, &vol1, &ExtractOptions::smart_to(&split_out), None, None)
        .unwrap();
    assert_eq!(res.output_dir, split_out.join("backup"));
    assert!(!split_out.join("backup.7z").exists());

    // Re-create smaller split archive at same path -> stale `.003` and `.004` must be cleaned up
    let small_file = tmp.path().join("small.bin");
    fs::write(&small_file, pseudo_random_bytes(120 * 1024, 19)).unwrap();
    let _vol1_new = create_archive(&engine, std::slice::from_ref(&small_file), &split_base, &split_opts, None, None)
        .unwrap();
    assert!(tmp.path().join("backup.7z.001").exists());
    assert!(tmp.path().join("backup.7z.002").exists());
    assert!(
        !tmp.path().join("backup.7z.003").exists(),
        "stale split volume .003 should have been cleaned up"
    );
    assert!(
        !tmp.path().join("backup.7z.004").exists(),
        "stale split volume .004 should have been cleaned up"
    );
}
