use std::io;
use std::process::Stdio;

#[cfg(unix)]
pub fn unwritable_output() -> io::Result<(Stdio, impl Sized)> {
    use nix::fcntl::{FcntlArg, OFlag, fcntl};
    use std::io::Write;

    let (reader, mut writer) = io::pipe()?;
    fcntl(&writer, FcntlArg::F_SETFL(OFlag::O_NONBLOCK))?;
    while writer.write(&[b' '; 4096]).is_ok() {}
    while writer.write(b" ").is_ok() {}
    Ok((writer.into(), reader))
}

#[cfg(not(unix))]
pub fn unwritable_output() -> io::Result<(Stdio, impl Sized)> {
    let file = tempfile::NamedTempFile::new()?;
    Ok((std::fs::File::open(file.path())?.into(), file))
}
