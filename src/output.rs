use crate::collector::FileMap;
use anyhow::{Context, Result};
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Compress and write data to a file
pub fn write_compressed(data: &FileMap, output_path: &Path) -> Result<()> {
    // Serialize to JSON
    let json = serde_json::to_vec(data).context("Failed to serialize data to JSON")?;

    // Open output file
    let file = File::create(output_path)
        .with_context(|| format!("Failed to create output file: {}", output_path.display()))?;

    // Compress with zstd level 6
    let mut encoder = zstd::Encoder::new(file, 6).context("Failed to create zstd encoder")?;

    encoder
        .write_all(&json)
        .context("Failed to write compressed data")?;

    encoder.finish().context("Failed to finish compression")?;

    Ok(())
}

/// Write text lines to a file
pub fn write_text_file(lines: &[String], output_path: &Path) -> Result<()> {
    let mut file = File::create(output_path)
        .with_context(|| format!("Failed to create file: {}", output_path.display()))?;

    for line in lines {
        writeln!(file, "{line}")?;
    }

    Ok(())
}

#[cfg(unix)]
pub fn fix_ownership(output_dir: &Path) -> Result<()> {
    use std::env;
    use std::fs;
    use std::os::unix::fs::chown;

    let uid_str = env::var("SUDO_UID").context("SUDO_UID not set")?;
    let gid_str = env::var("SUDO_GID").context("SUDO_GID not set")?;

    let uid = uid_str.parse::<u32>().context("Invalid SUDO_UID")?;
    let gid = gid_str.parse::<u32>().context("Invalid SUDO_GID")?;

    // Change ownership of output directory
    chown(output_dir, Some(uid), Some(gid))
        .with_context(|| format!("Failed to chown directory: {}", output_dir.display()))?;

    // Change ownership of all files in output directory
    if let Ok(entries) = fs::read_dir(output_dir) {
        for entry in entries.flatten() {
            let _ = chown(entry.path(), Some(uid), Some(gid));
        }
    }

    Ok(())
}

#[cfg(not(unix))]
pub fn fix_ownership(_output_dir: &Path) -> Result<()> {
    // No-op on non-Unix systems
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use tempfile::TempDir;

    #[test]
    fn test_write_compressed() {
        let temp_dir = TempDir::new().unwrap();
        let output_path = temp_dir.path().join("test.json.zst");

        let mut data = HashMap::new();
        data.insert("/test/file".to_string(), b"test content".to_vec());

        write_compressed(&data, &output_path).unwrap();
        assert!(output_path.exists());
    }

    #[test]
    fn test_write_text_file() {
        let temp_dir = TempDir::new().unwrap();
        let output_path = temp_dir.path().join("test.txt");

        let lines = vec!["line 1".to_string(), "line 2".to_string()];

        write_text_file(&lines, &output_path).unwrap();
        assert!(output_path.exists());

        let content = std::fs::read_to_string(&output_path).unwrap();
        assert!(content.contains("line 1"));
        assert!(content.contains("line 2"));
    }
}
