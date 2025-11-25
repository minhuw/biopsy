use biopsy::{collector, config, output, stats};
use std::collections::HashMap;
use std::fs;
use tempfile::TempDir;

#[tokio::test]
async fn test_collector_basic() {
    use biopsy::runtime;

    // This test will have permission errors when not run as root,
    // but should still collect some files
    let result = runtime::collect_files_concurrent().await;

    // Should succeed even with some failures
    assert!(result.is_ok(), "Collector should handle errors gracefully");

    let result = result.unwrap();

    // Should have at least some data or failures recorded
    let total_files = result.proc_data.len() + result.sys_data.len();
    let total_recorded = total_files + result.failed_files.len() + result.skipped_files.len();

    assert!(
        total_recorded > 0,
        "Should have collected, failed, or skipped at least some files"
    );
}

#[test]
fn test_compression_roundtrip() {
    let temp_dir = TempDir::new().unwrap();
    let output_path = temp_dir.path().join("test.json.zst");

    let mut test_data = HashMap::new();
    test_data.insert("/test/file1".to_string(), b"content1".to_vec());
    test_data.insert("/test/file2".to_string(), b"content2".to_vec());

    // Write compressed
    output::write_compressed(&test_data, &output_path).unwrap();

    // Verify file exists
    assert!(output_path.exists());

    // Verify file is not empty
    let metadata = fs::metadata(&output_path).unwrap();
    assert!(metadata.len() > 0);

    // Decompress and verify using zstd library
    let compressed = fs::read(&output_path).unwrap();
    let decompressed = zstd::decode_all(&compressed[..]).unwrap();
    let parsed: HashMap<String, Vec<u8>> = serde_json::from_slice(&decompressed).unwrap();

    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed.get("/test/file1").unwrap(), b"content1");
    assert_eq!(parsed.get("/test/file2").unwrap(), b"content2");
}

#[test]
fn test_text_file_output() {
    let temp_dir = TempDir::new().unwrap();
    let output_path = temp_dir.path().join("test.txt");

    let lines = vec![
        "line 1".to_string(),
        "line 2".to_string(),
        "line 3".to_string(),
    ];

    output::write_text_file(&lines, &output_path).unwrap();

    let content = fs::read_to_string(&output_path).unwrap();

    assert!(content.contains("line 1"));
    assert!(content.contains("line 2"));
    assert!(content.contains("line 3"));
}

#[test]
fn test_skip_patterns() {
    assert!(config::should_skip("/proc/kcore"));
    assert!(config::should_skip("/proc/kmem"));
    assert!(config::should_skip("/proc/1234/status"));
    assert!(config::should_skip("/proc/self"));
    assert!(config::should_skip("/sys/power/state"));

    assert!(!config::should_skip("/proc/cpuinfo"));
    assert!(!config::should_skip("/proc/meminfo"));
    assert!(!config::should_skip("/sys/class/net/eth0/address"));
}

#[test]
fn test_binary_detection() {
    // Plain text
    let text = b"This is plain text\nWith multiple lines\n";
    assert!(!config::is_binary_content(text));

    // Too small to check
    let small = b"short";
    assert!(!config::is_binary_content(small));

    // High null byte ratio (>30%)
    let mut binary = vec![0u8; 200];
    binary[0..9].copy_from_slice(b"Some text");
    assert!(config::is_binary_content(&binary));

    // Low null byte ratio (<30%)
    let mut mostly_text = vec![b'A'; 200];
    mostly_text[0..20].fill(0);
    assert!(!config::is_binary_content(&mostly_text));
}

#[test]
fn test_stats_serialization() {
    let mut stats = stats::DumpStats::new();
    stats.proc_files = 100;
    stats.sys_files = 500;
    stats.total_size_bytes = 1024 * 1024;
    stats.skipped_files = 10;
    stats.failed_files = 5;
    stats.collection_time_seconds = 3.5;
    stats.compression_time_seconds = 0.5;
    stats.total_time_seconds = 4.0;

    let json = serde_json::to_string(&stats).unwrap();

    assert!(json.contains("\"proc_files\":100"));
    assert!(json.contains("\"sys_files\":500"));
    assert!(json.contains("\"total_size_bytes\":1048576"));
}

#[test]
fn test_collection_result() {
    let mut result = collector::CollectionResult::new();

    assert_eq!(result.proc_data.len(), 0);
    assert_eq!(result.sys_data.len(), 0);
    assert_eq!(result.total_size(), 0);

    result
        .proc_data
        .insert("/proc/test".to_string(), vec![1, 2, 3]);
    result
        .sys_data
        .insert("/sys/test".to_string(), vec![4, 5, 6, 7]);

    assert_eq!(result.total_size(), 7);
}

#[test]
fn test_max_file_size_constant() {
    assert_eq!(config::MAX_FILE_SIZE, 10 * 1024 * 1024);
}

#[test]
fn test_dangerous_files_list() {
    assert!(config::DANGEROUS_FILES.contains(&"/proc/kcore"));
    assert!(config::DANGEROUS_FILES.contains(&"/proc/kmem"));
    assert!(config::DANGEROUS_FILES.contains(&"/proc/vmcore"));
    assert!(config::DANGEROUS_FILES.contains(&"/proc/sys/kernel/random/uuid"));
}

#[test]
fn test_proc_dirs_not_empty() {
    assert!(!config::PROC_DIRS.is_empty());
    assert!(config::PROC_DIRS.contains(&"cpuinfo"));
    assert!(config::PROC_DIRS.contains(&"meminfo"));
}

#[test]
fn test_sys_dirs_not_empty() {
    assert!(!config::SYS_DIRS.is_empty());
    assert!(config::SYS_DIRS.contains(&"class/net"));
    assert!(config::SYS_DIRS.contains(&"devices/system/cpu"));
}
