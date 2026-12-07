use std::io::Write;
use std::path::Path;

pub fn file_meets_ready_threshold(path: &Path, expected_size: u64) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => meta.len() == expected_size,
        _ => false,
    }
}

pub fn probe_writable(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".oneasr-write-probe-{}", std::process::id()));
    let mut f = std::fs::File::create(&probe)?;
    f.write_all(b"ok")?;
    f.flush()?;
    drop(f);
    std::fs::remove_file(&probe)
}
