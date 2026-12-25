use std::collections::HashMap;

pub type FileMap = HashMap<String, Vec<u8>>;

#[derive(Debug, Default)]
pub struct CollectionResult {
    pub proc_data: FileMap,
    pub sys_data: FileMap,
    pub skipped_files: Vec<String>,
    /// Number of files that could not be read; their error is stored as the file's content.
    pub failed_files: usize,
}

impl CollectionResult {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn total_size(&self) -> u64 {
        let proc_size: usize = self.proc_data.values().map(|v| v.len()).sum();
        let sys_size: usize = self.sys_data.values().map(|v| v.len()).sum();
        (proc_size + sys_size) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_collection_result() {
        let mut result = CollectionResult::new();
        result
            .proc_data
            .insert("/proc/cpuinfo".to_string(), vec![1, 2, 3]);
        result
            .sys_data
            .insert("/sys/class/net/eth0".to_string(), vec![4, 5, 6, 7]);

        assert_eq!(result.total_size(), 7);
        assert_eq!(result.proc_data.len(), 1);
        assert_eq!(result.sys_data.len(), 1);
    }
}
