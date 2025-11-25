use crate::collector;
use crate::config::{is_binary_content, should_skip, MAX_FILE_SIZE, PROC_DIRS, SYS_DIRS};
use crate::output::{fix_ownership, write_compressed, write_text_file};
use crate::stats::DumpStats;
use anyhow::{Context, Result};
use std::path::PathBuf;
use std::time::Instant;
use tokio::fs;
use tokio::task;

pub fn run_dump(output_dir: PathBuf, fix_owner: bool, start: Instant) -> Result<()> {
    // Create tokio runtime
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("Failed to create tokio runtime")?;

    rt.block_on(async { execute_dump(output_dir, fix_owner, start).await })
}

async fn execute_dump(output_dir: PathBuf, fix_owner: bool, start: Instant) -> Result<()> {
    let mut stats = DumpStats::new();

    // Create output directory
    fs::create_dir_all(&output_dir).await.with_context(|| {
        format!(
            "Failed to create output directory: {}",
            output_dir.display()
        )
    })?;

    // Collect files using truly async concurrent collection
    let collection_start = Instant::now();
    let result = collect_files_concurrent().await?;
    stats.collection_time_seconds = collection_start.elapsed().as_secs_f64();

    stats.proc_files = result.proc_data.len();
    stats.sys_files = result.sys_data.len();
    stats.total_size_bytes = result.total_size();
    stats.skipped_files = result.skipped_files.len();
    stats.failed_files = result.failed_files.len();

    // Compress and write files
    let compression_start = Instant::now();

    let proc_path = output_dir.join("proc_dump.json.zst");
    let sys_path = output_dir.join("sys_dump.json.zst");
    let failed_path = output_dir.join("failed_files.txt");
    let skipped_path = output_dir.join("skipped_files.txt");

    // Spawn compression tasks
    let proc_task = {
        let data = result.proc_data;
        let path = proc_path.clone();
        task::spawn_blocking(move || write_compressed(&data, &path))
    };

    let sys_task = {
        let data = result.sys_data;
        let path = sys_path.clone();
        task::spawn_blocking(move || write_compressed(&data, &path))
    };

    let failed_task = {
        let lines = result.failed_files;
        let path = failed_path.clone();
        task::spawn_blocking(move || write_text_file(&lines, &path))
    };

    let skipped_task = {
        let lines = result.skipped_files;
        let path = skipped_path.clone();
        task::spawn_blocking(move || write_text_file(&lines, &path))
    };

    // Wait for all tasks
    proc_task
        .await
        .context("Proc compression task panicked")??;
    sys_task.await.context("Sys compression task panicked")??;
    failed_task.await.context("Failed files task panicked")??;
    skipped_task
        .await
        .context("Skipped files task panicked")??;

    stats.compression_time_seconds = compression_start.elapsed().as_secs_f64();

    // Fix ownership if requested
    if fix_owner {
        task::spawn_blocking(move || fix_ownership(&output_dir))
            .await
            .context("Ownership fix task panicked")??;
    }

    stats.total_time_seconds = start.elapsed().as_secs_f64();

    // Print stats to stdout
    stats.print_json();

    Ok(())
}

/// Concurrent async file collection
/// Recursively spawns tasks for directories and files, allowing parallel I/O
pub async fn collect_files_concurrent() -> Result<collector::CollectionResult> {
    use tokio::sync::mpsc;

    // Create channel for collecting results
    let (tx, mut rx) = mpsc::unbounded_channel();

    // Collect /proc files concurrently
    let mut proc_handles = vec![];
    for dir in PROC_DIRS {
        let path = PathBuf::from("/proc").join(dir);
        match tokio::fs::try_exists(&path).await {
            Ok(true) => {
                let tx = tx.clone();
                proc_handles.push(tokio::spawn(async move {
                    collect_path_recursive(path, tx, true).await
                }));
            }
            Ok(false) => {}
            Err(e) => {
                let _ = tx.send(CollectionItem::Failed {
                    path: path.to_string_lossy().to_string(),
                    error: e.to_string(),
                    is_proc: true,
                });
            }
        }
    }

    // Collect /sys files concurrently
    let mut sys_handles = vec![];
    for dir in SYS_DIRS {
        let path = PathBuf::from("/sys").join(dir);
        match tokio::fs::try_exists(&path).await {
            Ok(true) => {
                let tx = tx.clone();
                sys_handles.push(tokio::spawn(async move {
                    collect_path_recursive(path, tx, false).await
                }));
            }
            Ok(false) => {}
            Err(e) => {
                let _ = tx.send(CollectionItem::Failed {
                    path: path.to_string_lossy().to_string(),
                    error: e.to_string(),
                    is_proc: false,
                });
            }
        }
    }

    // Collect pci devices
    let sys_devices = PathBuf::from("/sys/devices");
    match tokio::fs::try_exists(&sys_devices).await {
        Ok(false) => {}
        Err(e) => {
            let _ = tx.send(CollectionItem::Failed {
                path: sys_devices.to_string_lossy().to_string(),
                error: e.to_string(),
                is_proc: false,
            });
        }
        Ok(true) => {
            let sys_devices_str = sys_devices.to_string_lossy().to_string();
            match tokio::fs::read_dir(&sys_devices).await {
                Ok(mut entries) => loop {
                    match entries.next_entry().await {
                        Ok(Some(entry)) => {
                            if let Ok(name) = entry.file_name().into_string() {
                                if name.starts_with("pci") {
                                    let tx = tx.clone();
                                    let path = entry.path();
                                    sys_handles.push(tokio::spawn(async move {
                                        collect_path_recursive(path, tx, false).await
                                    }));
                                }
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            let _ = tx.send(CollectionItem::Failed {
                                path: sys_devices_str.clone(),
                                error: e.to_string(),
                                is_proc: false,
                            });
                            continue;
                        }
                    }
                },
                Err(e) => {
                    let _ = tx.send(CollectionItem::Failed {
                        path: sys_devices_str,
                        error: e.to_string(),
                        is_proc: false,
                    });
                }
            }
        }
    }

    // Drop the original sender so channel closes when all workers are done
    drop(tx);

    // Wait for all tasks in background
    tokio::spawn(async move {
        for handle in proc_handles {
            let _ = handle.await;
        }
        for handle in sys_handles {
            let _ = handle.await;
        }
    });

    // Collect all results from channel
    let mut result = collector::CollectionResult::new();
    while let Some(item) = rx.recv().await {
        match item {
            CollectionItem::File {
                path,
                content,
                is_proc,
            } => {
                if is_proc {
                    result.proc_data.insert(path, content);
                } else {
                    result.sys_data.insert(path, content);
                }
            }
            CollectionItem::Skipped(path) => {
                result.skipped_files.push(path);
            }
            CollectionItem::Failed {
                path,
                error,
                is_proc,
            } => {
                let error_content = format!("[error: {error}]");
                if is_proc {
                    result
                        .proc_data
                        .insert(path.clone(), error_content.into_bytes());
                } else {
                    result
                        .sys_data
                        .insert(path.clone(), error_content.into_bytes());
                }
                result.failed_files.push(format!("{path}: {error}"));
            }
        }
    }

    Ok(result)
}

#[derive(Debug)]
enum CollectionItem {
    File {
        path: String,
        content: Vec<u8>,
        is_proc: bool,
    },
    Skipped(String),
    Failed {
        path: String,
        error: String,
        is_proc: bool,
    },
}

/// Recursively collect a directory tree with balanced concurrency
/// Spawns tasks only for subdirectories, reads files sequentially within each directory
fn collect_path_recursive(
    path: PathBuf,
    tx: tokio::sync::mpsc::UnboundedSender<CollectionItem>,
    is_proc: bool,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>> {
    Box::pin(async move {
        let path_str = path.to_string_lossy().to_string();

        // Check if should skip
        if should_skip(&path_str) {
            let _ = tx.send(CollectionItem::Skipped(path_str));
            return Ok(());
        }

        // Check if it's a file, directory, or symlink (use symlink_metadata to detect symlinks)
        let metadata = match tokio::fs::symlink_metadata(&path).await {
            Ok(m) => m,
            Err(e) => {
                let _ = tx.send(CollectionItem::Failed {
                    path: path_str,
                    error: e.to_string(),
                    is_proc,
                });
                return Ok(());
            }
        };

        // Handle symlinks first (before checking is_dir/is_file which would be false for symlinks)
        if metadata.is_symlink() {
            match tokio::fs::read_link(&path).await {
                Ok(target) => {
                    let link_text = format!("[symlink -> {}]", target.display());
                    let _ = tx.send(CollectionItem::File {
                        path: path_str,
                        content: link_text.into_bytes(),
                        is_proc,
                    });
                }
                Err(e) => {
                    let _ = tx.send(CollectionItem::Failed {
                        path: path_str,
                        error: e.to_string(),
                        is_proc,
                    });
                }
            }
            return Ok(());
        }

        if metadata.is_dir() {
            // Read directory entries
            let mut read_dir = match tokio::fs::read_dir(&path).await {
                Ok(rd) => rd,
                Err(e) => {
                    let _ = tx.send(CollectionItem::Failed {
                        path: path_str,
                        error: e.to_string(),
                        is_proc,
                    });
                    return Ok(());
                }
            };

            // Collect subdirectories and files separately
            let mut subdirs = Vec::new();
            let mut files = Vec::new();

            loop {
                match read_dir.next_entry().await {
                    Ok(Some(entry)) => {
                        let entry_path = entry.path();
                        let entry_path_str = entry_path.to_string_lossy().to_string();

                        if should_skip(&entry_path_str) {
                            let _ = tx.send(CollectionItem::Skipped(entry_path_str));
                            continue;
                        }

                        match entry.file_type().await {
                            Ok(ft) if ft.is_dir() => subdirs.push(entry_path),
                            Ok(ft) if ft.is_symlink() => {
                                // Handle symlink immediately
                                match tokio::fs::read_link(&entry_path).await {
                                    Ok(target) => {
                                        let link_text =
                                            format!("[symlink -> {}]", target.display());
                                        let _ = tx.send(CollectionItem::File {
                                            path: entry_path_str,
                                            content: link_text.into_bytes(),
                                            is_proc,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = tx.send(CollectionItem::Failed {
                                            path: entry_path_str,
                                            error: e.to_string(),
                                            is_proc,
                                        });
                                    }
                                }
                            }
                            Ok(_) => files.push(entry_path),
                            Err(e) => {
                                let _ = tx.send(CollectionItem::Failed {
                                    path: entry_path_str,
                                    error: e.to_string(),
                                    is_proc,
                                });
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        // Report read_dir errors and continue instead of returning
                        let _ = tx.send(CollectionItem::Failed {
                            path: path_str.clone(),
                            error: e.to_string(),
                            is_proc,
                        });
                        continue;
                    }
                }
            }

            // Process files sequentially in this directory (no spawning)
            for file_path in files {
                let file_path_str = file_path.to_string_lossy().to_string();

                match tokio::fs::metadata(&file_path).await {
                    Ok(file_metadata) => {
                        if file_metadata.len() > MAX_FILE_SIZE {
                            let _ = tx.send(CollectionItem::Skipped(format!(
                                "{file_path_str}: file too large ({} bytes)",
                                file_metadata.len()
                            )));
                            continue;
                        }

                        match tokio::fs::read(&file_path).await {
                            Ok(content) => {
                                if is_binary_content(&content) {
                                    let _ = tx.send(CollectionItem::Skipped(format!(
                                        "{file_path_str}: binary content detected"
                                    )));
                                } else {
                                    let _ = tx.send(CollectionItem::File {
                                        path: file_path_str,
                                        content,
                                        is_proc,
                                    });
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(CollectionItem::Failed {
                                    path: file_path_str,
                                    error: e.to_string(),
                                    is_proc,
                                });
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(CollectionItem::Failed {
                            path: file_path_str,
                            error: e.to_string(),
                            is_proc,
                        });
                    }
                }
            }

            // Spawn concurrent tasks for subdirectories only
            let mut tasks = Vec::new();
            for subdir in subdirs {
                let tx_clone = tx.clone();
                tasks.push(tokio::spawn(collect_path_recursive(
                    subdir, tx_clone, is_proc,
                )));
            }

            // Wait for all subdirectory tasks
            for task in tasks {
                let _ = task.await;
            }
        } else {
            // Regular file (if called directly on a file)
            if metadata.len() > MAX_FILE_SIZE {
                let _ = tx.send(CollectionItem::Skipped(format!(
                    "{path_str}: file too large ({} bytes)",
                    metadata.len()
                )));
                return Ok(());
            }

            match tokio::fs::read(&path).await {
                Ok(content) => {
                    if is_binary_content(&content) {
                        let _ = tx.send(CollectionItem::Skipped(format!(
                            "{path_str}: binary content detected"
                        )));
                    } else {
                        let _ = tx.send(CollectionItem::File {
                            path: path_str,
                            content,
                            is_proc,
                        });
                    }
                }
                Err(e) => {
                    let _ = tx.send(CollectionItem::Failed {
                        path: path_str,
                        error: e.to_string(),
                        is_proc,
                    });
                }
            }
        }

        Ok(())
    })
}
