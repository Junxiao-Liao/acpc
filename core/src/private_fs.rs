use std::fs::{DirBuilder, File, Metadata, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

const SMALLEST_FILE_ON_DISK: u64 = 4096;

pub fn create_private_dir_all(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    restrict_dir_mode(&mut builder);
    builder.create(path)
}

pub fn open_private_append(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    restrict_file_mode(&mut options);
    let file = options.open(path)?;
    set_private_file_mode(path)?;
    Ok(file)
}

pub fn write_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    restrict_file_mode(&mut options);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    set_private_file_mode(path)
}

pub fn create_private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    restrict_file_mode(&mut options);
    let file = options.open(path)?;
    set_private_file_mode(path)?;
    Ok(file)
}

pub fn keep_on_disk(file: &File) -> io::Result<()> {
    file.sync_all()
}

pub fn set_executable_private(path: &Path) -> io::Result<()> {
    set_executable_private_mode(path)
}

pub fn set_private_file_mode(path: &Path) -> io::Result<()> {
    set_private_mode(path)
}

pub fn is_private_directory(metadata: &Metadata) -> bool {
    directory_is_private(metadata)
}

pub fn remove_locked_dir_all(folder: &Path) -> io::Result<()> {
    std::fs::remove_dir_all(folder).or_else(|error| {
        if error.kind() != io::ErrorKind::PermissionDenied {
            return Err(error);
        }
        unlock_folders(folder);
        std::fs::remove_dir_all(folder)
    })
}

fn unlock_folders(folder: &Path) {
    let _ = set_executable_private(folder);
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            unlock_folders(&entry.path());
        }
    }
}

pub fn space_taken(folder: &Path) -> u64 {
    let entries = std::fs::read_dir(folder).or_else(|error| {
        if error.kind() != io::ErrorKind::PermissionDenied {
            return Err(error);
        }
        set_executable_private(folder)?;
        std::fs::read_dir(folder)
    });
    entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(metadata) if metadata.is_dir() => SMALLEST_FILE_ON_DISK + space_taken(&entry.path()),
            Ok(metadata) => metadata
                .len()
                .next_multiple_of(SMALLEST_FILE_ON_DISK)
                .max(SMALLEST_FILE_ON_DISK),
            Err(_) => 0,
        })
        .sum()
}

pub fn restrict_dir_mode(builder: &mut DirBuilder) {
    restrict_builder_mode(builder);
}

pub fn restrict_file_mode(options: &mut OpenOptions) {
    restrict_options_mode(options);
}

#[cfg(unix)]
fn restrict_builder_mode(builder: &mut DirBuilder) {
    builder.mode(0o700);
}

#[cfg(not(unix))]
fn restrict_builder_mode(_: &mut DirBuilder) {}

#[cfg(unix)]
fn restrict_options_mode(options: &mut OpenOptions) {
    options.mode(0o600);
}

#[cfg(not(unix))]
fn restrict_options_mode(_: &mut OpenOptions) {}

#[cfg(unix)]
fn set_private_mode(path: &Path) -> io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn set_private_mode(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn set_executable_private_mode(path: &Path) -> io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn set_executable_private_mode(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn directory_is_private(metadata: &Metadata) -> bool {
    metadata.permissions().mode() & 0o077 == 0
}

#[cfg(not(unix))]
fn directory_is_private(_: &Metadata) -> bool {
    true
}
