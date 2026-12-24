use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MAX_ACTIVE_BYTES: u64 = 2 * 1024 * 1024;
const ROTATED_BACKUPS: usize = 2;
const BUFFER_BYTES: usize = 8 * 1024;
const FLUSH_INTERVAL: Duration = Duration::from_millis(250);

pub struct JsonlSink {
    path: PathBuf,
    file: BufWriter<File>,
    bytes: u64,
    max_active_bytes: u64,
    last_flush: Instant,
}

fn max_active_bytes() -> u64 {
    std::env::var("ACPC_LOG_MAX_BYTES")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(MAX_ACTIVE_BYTES)
        .max(1024)
}

impl JsonlSink {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::open_with_limit(path, max_active_bytes())
    }

    pub fn open_with_limit(path: &Path, max_active_bytes: u64) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            create_private_dirs(parent)?;
        }
        let file = open_private_append(path)?;
        let bytes = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        Ok(Self {
            path: path.to_path_buf(),
            file: BufWriter::with_capacity(BUFFER_BYTES, file),
            bytes,
            max_active_bytes: max_active_bytes.max(1024),
            last_flush: Instant::now(),
        })
    }

    pub fn write_line(&mut self, line: &str) -> io::Result<()> {
        let incoming = line.len() as u64 + 1;
        if self.bytes > 0 && self.bytes + incoming > self.max_active_bytes {
            self.rotate()?;
        }
        if let Err(error) = self.file.write_all(line.as_bytes()) {
            self.flush_after_error();
            return Err(error);
        }
        if let Err(error) = self.file.write_all(b"\n") {
            self.flush_after_error();
            return Err(error);
        }
        self.bytes += incoming;
        if self.last_flush.elapsed() >= FLUSH_INTERVAL {
            self.file.flush()?;
            self.last_flush = Instant::now();
        }
        Ok(())
    }

    fn flush_after_error(&mut self) {
        let _ = self.file.flush();
        self.last_flush = Instant::now();
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file.flush()?;
        self.last_flush = Instant::now();
        for index in (1..=ROTATED_BACKUPS).rev() {
            let source = rotated_path(&self.path, index - 1);
            let target = rotated_path(&self.path, index);
            if source.exists() {
                let _ = std::fs::rename(&source, &target);
            }
        }
        self.file = BufWriter::with_capacity(BUFFER_BYTES, open_private_append(&self.path)?);
        self.bytes = 0;
        Ok(())
    }
}

impl Drop for JsonlSink {
    fn drop(&mut self) {
        let _ = self.file.flush();
    }
}

fn rotated_path(path: &Path, index: usize) -> PathBuf {
    if index == 0 {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "log".to_owned());
    let name = match path.extension() {
        Some(extension) => format!("{stem}.{index}.{}", extension.to_string_lossy()),
        None => format!("{stem}.{index}"),
    };
    path.with_file_name(name)
}

pub fn create_private_dirs(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

pub fn open_private_append(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
