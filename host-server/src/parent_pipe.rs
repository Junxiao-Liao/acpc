use std::io;

use tokio::sync::oneshot;

pub(crate) fn watch() -> io::Result<oneshot::Receiver<io::Result<()>>> {
    let (send, receive) = oneshot::channel();
    std::thread::Builder::new()
        .name(String::from("acpc-parent-pipe"))
        .spawn(move || {
            let result = io::copy(&mut io::stdin().lock(), &mut io::sink()).map(|_| ());
            let _ = send.send(result);
        })?;
    Ok(receive)
}
