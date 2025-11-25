use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DumpStats {
    pub proc_files: usize,
    pub sys_files: usize,
    pub total_size_bytes: u64,
    pub skipped_files: usize,
    pub failed_files: usize,
    pub collection_time_seconds: f64,
    pub compression_time_seconds: f64,
    pub total_time_seconds: f64,
}

impl DumpStats {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn print_json(&self) {
        match serde_json::to_string_pretty(self) {
            Ok(json) => println!("{json}"),
            Err(e) => eprintln!("Failed to serialize stats: {e}"),
        }
    }
}
