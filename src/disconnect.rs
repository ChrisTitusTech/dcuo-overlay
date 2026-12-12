//! Bounded, read-only observation of the game's disconnect reason record.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: u32 = 0x01adacab;
const RECORD_LEN: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Record {
    modified: SystemTime,
    bytes: [u8; RECORD_LEN],
}

#[derive(Default)]
pub(crate) struct Watcher {
    path: Option<PathBuf>,
    initialized: bool,
    last: Option<Record>,
}

impl Watcher {
    /// Returns a diagnostic only for a new complete record after attachment.
    pub(crate) fn poll(&mut self, executable: &Path) -> Option<String> {
        let path = reason_path(executable)?;
        if self.path.as_ref() != Some(&path) {
            self.path = Some(path.clone());
            self.initialized = false;
            self.last = None;
        }
        let record = read_record(&path);
        if !self.initialized {
            self.initialized = true;
            self.last = record;
            return None;
        }
        let record = record?;
        if self.last.as_ref() == Some(&record) {
            return None;
        }
        let words: Vec<_> = record
            .bytes
            .chunks_exact(4)
            .map(|word| u32::from_le_bytes(word.try_into().expect("four-byte word")))
            .collect();
        let timestamp = match record.modified.duration_since(UNIX_EPOCH) {
            Ok(time) => format!("{}.{:09} Unix seconds", time.as_secs(), time.subsec_nanos()),
            Err(_) => "before Unix epoch".to_owned(),
        };
        self.last = Some(record);
        Some(format!(
            "LastDisconnectReason.txt updated at {timestamp}: raw code <0x{:04x},{},{}>",
            words[1], words[2], words[3]
        ))
    }
}

fn reason_path(executable: &Path) -> Option<PathBuf> {
    Some(crate::session::game_data_path(executable)?.join("LastDisconnectReason.txt"))
}

fn read_record(path: &Path) -> Option<Record> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() != RECORD_LEN as u64 {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let before = file.metadata().ok()?;
    if !before.is_file() || before.len() != RECORD_LEN as u64 {
        return None;
    }
    let modified = before.modified().ok()?;
    let mut bytes = [0; RECORD_LEN];
    file.read_exact(&mut bytes).ok()?;
    let after = file.metadata().ok()?;
    let current = fs::metadata(path).ok()?;
    if after.len() != RECORD_LEN as u64
        || current.len() != RECORD_LEN as u64
        || after.modified().ok()? != modified
        || current.modified().ok()? != modified
        || u32::from_le_bytes(bytes[..4].try_into().ok()?) != MAGIC
    {
        return None;
    }
    Some(Record { modified, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Fixture {
        root: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "dcuo-disconnect-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(root.join("UNREAL3/BINARIES/WIN64")).unwrap();
            fs::create_dir_all(root.join("UNREAL3/DCGAME")).unwrap();
            Self { root }
        }
        fn exe(&self) -> PathBuf {
            self.root.join("UNREAL3/BINARIES/WIN64/DCGAME.EXE")
        }
        fn path(&self) -> PathBuf {
            self.root.join("UNREAL3/DCGAME/LastDisconnectReason.txt")
        }
        fn write(&self, code: u32) {
            let bytes: Vec<_> = [MAGIC, code, 2, 3]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect();
            fs::write(self.path(), bytes).unwrap();
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn ignores_stale_record_and_reports_new_values_once() {
        let fixture = Fixture::new();
        fixture.write(7);
        let mut watcher = Watcher::default();
        assert!(watcher.poll(&fixture.exe()).is_none());
        fixture.write(8);
        let message = watcher.poll(&fixture.exe()).unwrap();
        assert!(message.contains("<0x0008,2,3>"));
        assert!(message.contains("Unix seconds"));
        assert!(watcher.poll(&fixture.exe()).is_none());
    }

    #[test]
    fn absent_file_partial_invalid_and_oversized_records_are_safe() {
        let fixture = Fixture::new();
        let mut watcher = Watcher::default();
        assert!(watcher.poll(&fixture.exe()).is_none());
        for bytes in [vec![0; 4], vec![0; 16], vec![0; 17]] {
            fs::write(fixture.path(), bytes).unwrap();
            assert!(watcher.poll(&fixture.exe()).is_none());
        }
        fixture.write(9);
        assert!(watcher.poll(&fixture.exe()).is_some());
    }

    #[test]
    fn identical_rewrite_with_new_timestamp_is_reported() {
        let fixture = Fixture::new();
        fixture.write(7);
        let mut watcher = Watcher::default();
        assert!(watcher.poll(&fixture.exe()).is_none());
        let file = File::options().write(true).open(fixture.path()).unwrap();
        file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(42))
            .unwrap();
        assert!(
            watcher
                .poll(&fixture.exe())
                .unwrap()
                .contains("42.000000000")
        );
        assert!(watcher.poll(&fixture.exe()).is_none());
    }

    #[test]
    fn changing_installation_resets_baseline_and_supports_win64() {
        let first = Fixture::new();
        let second = Fixture::new();
        first.write(1);
        second.write(2);
        let mut watcher = Watcher::default();
        assert!(watcher.poll(&first.exe()).is_none());
        assert!(watcher.poll(&second.exe()).is_none());
        second.write(3);
        assert!(watcher.poll(&second.exe()).is_some());
        assert!(watcher.poll(Path::new("/tmp/DCGAME.EXE")).is_none());
    }
}
