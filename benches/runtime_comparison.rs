use biopsy::output;
use criterion::{criterion_group, criterion_main, Criterion};
use std::hint::black_box;
use std::path::PathBuf;

/// End-to-end benchmark for tokio runtime (collection + compression + write)
fn bench_end_to_end(c: &mut Criterion) {
    let mut group = c.benchmark_group("end_to_end");
    group.sample_size(10); // Reduce sample size for slower operations

    // Note: This benchmark tests against real /proc and /sys
    // Results may vary based on system state and permissions

    // Run once to show statistics
    println!("\n╔══════════════════════════════════════════════════════════════════════════════╗");
    println!("║                End-to-End Pipeline Benchmark (Tokio)                        ║");
    println!("║              (Collection + Compression + File Writing)                       ║");
    println!("╚══════════════════════════════════════════════════════════════════════════════╝\n");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        match biopsy::runtime::collect_files_concurrent().await {
            Ok(result) => {
                let proc_files = result.proc_data.len();
                let sys_files = result.sys_data.len();
                let total_files = proc_files + sys_files;
                let total_size = result.total_size();
                let skipped = result.skipped_files.len();
                let failed = result.failed_files.len();

                println!("  Collected:");
                println!("    /proc files:      {:>6}", proc_files);
                println!("    /sys files:       {:>6}", sys_files);
                println!("    Total files:      {:>6}", total_files);
                println!(
                    "    Total size:       {:>6.2} MB",
                    total_size as f64 / 1024.0 / 1024.0
                );
                println!();
                println!("  Skipped/Failed:");
                println!("    Skipped files:    {:>6}", skipped);
                println!("    Failed files:     {:>6}", failed);
                println!("\n{}\n", "─".repeat(80));
            }
            Err(e) => {
                eprintln!("Warning: Failed to collect statistics: {}\n", e);
            }
        }
    });

    // Tokio concurrent collector with parallel compression
    group.bench_function("tokio_concurrent", |b| {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();

        b.iter(|| {
            rt.block_on(async {
                // Concurrent collection
                let result = biopsy::runtime::collect_files_concurrent().await.unwrap();

                let output_dir = PathBuf::from("/tmp/bench_tokio");
                tokio::fs::create_dir_all(&output_dir).await.unwrap();

                // Parallel compression
                let proc_data = result.proc_data;
                let sys_data = result.sys_data;
                let proc_path = output_dir.join("proc_dump.json.zst");
                let sys_path = output_dir.join("sys_dump.json.zst");

                let proc_task = tokio::task::spawn_blocking(move || {
                    output::write_compressed(&proc_data, &proc_path)
                });
                let sys_task = tokio::task::spawn_blocking(move || {
                    output::write_compressed(&sys_data, &sys_path)
                });

                proc_task.await.unwrap().unwrap();
                sys_task.await.unwrap().unwrap();

                black_box(());
            })
        });
    });

    group.finish();
}

criterion_group!(benches, bench_end_to_end);
criterion_main!(benches);
