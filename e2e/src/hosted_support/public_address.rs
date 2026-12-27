use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt, copy};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use super::HOSTNAME;

pub struct PublicAddress {
    pub origin: String,
    accept_loop: JoinHandle<()>,
}

impl Drop for PublicAddress {
    fn drop(&mut self) {
        self.accept_loop.abort();
    }
}

impl PublicAddress {
    pub async fn in_front_of(host: SocketAddr) -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?.to_string();
        let origin = format!("http://{address}");
        let accept_loop = tokio::spawn(async move {
            while let Ok((visitor, _)) = listener.accept().await {
                tokio::spawn(pass_on(visitor, host, address.clone()));
            }
        });
        Ok(Self {
            origin,
            accept_loop,
        })
    }
}

async fn pass_on(visitor: TcpStream, host: SocketAddr, address: String) -> std::io::Result<()> {
    let (mut from_visitor, mut to_visitor) = visitor.into_split();
    let (mut from_host, mut to_host) = TcpStream::connect(host).await?.into_split();
    let answers = tokio::spawn(async move { copy(&mut from_host, &mut to_visitor).await });
    let mut bytes = vec![0; 64 * 1024];
    loop {
        let count = from_visitor.read(&mut bytes).await?;
        if count == 0 {
            break;
        }
        match std::str::from_utf8(&bytes[..count]) {
            Ok(text) => {
                let renamed = text.replace(&address, HOSTNAME);
                to_host.write_all(renamed.as_bytes()).await?;
            }
            Err(_) => to_host.write_all(&bytes[..count]).await?,
        }
    }
    drop(to_host);
    answers.await??;
    Ok(())
}
