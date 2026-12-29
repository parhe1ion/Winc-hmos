//! 同进程内的受控 SSH 两端。密钥仅存在于本次测试的内存中。
use anyhow::{Context, Result, ensure};
use russh::{
    Channel, ChannelId, Disconnect, client,
    keys::{Algorithm, PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate},
    server,
};
use std::{fs, path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::oneshot,
    task::spawn_blocking,
};
use tokio_util::io::SyncIoBridge;
use winc_backend::{Target, remote};
use winc_editor::{Command, Document, DocumentId};

struct Client(PublicKey);
impl client::Handler for Client {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        peer: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(matches!(peer,PublicKeyOrCertificate::PublicKey{key,..} if *key==self.0))
    }
}

struct Server {
    client: PublicKey,
    opened: Option<oneshot::Sender<Channel<server::Msg>>>,
}
impl server::Handler for Server {
    type Error = russh::Error;
    async fn auth_publickey(
        &mut self,
        user: &str,
        key: server::VerifiedPublicKey<'_>,
    ) -> Result<server::Auth, Self::Error> {
        Ok(if user == "probe" && key.public_key == &self.client {
            server::Auth::Accept
        } else {
            server::Auth::reject()
        })
    }
    async fn channel_open_session(
        &mut self,
        ch: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<(), Self::Error> {
        if let Some(tx) = self.opened.take() {
            reply.accept().await;
            let _ = tx.send(ch);
        }
        Ok(())
    }
    async fn exec_request(
        &mut self,
        ch: ChannelId,
        data: &[u8],
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        if data == b"winc-server" {
            session.channel_success(ch)
        } else {
            session.channel_failure(ch)
        }
    }
}

pub fn probe(root: &Path, tcp: bool) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), async {
            if tcp {
                let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                    .await
                    .context("监听回环地址")?;
                let (client, (server, peer)) = tokio::try_join!(
                    tokio::net::TcpStream::connect(listener.local_addr()?),
                    listener.accept()
                )?;
                ensure!(client.local_addr()? == peer);
                drop(listener);
                session(root, client, server).await
            } else {
                let (client, server) = tokio::io::duplex(65536);
                session(root, client, server).await
            }
        })
        .await
    });
    runtime.shutdown_timeout(super::LIMIT);
    result?
}

async fn session<S: AsyncRead + AsyncWrite + Send + Unpin + 'static>(
    root: &Path,
    client_io: S,
    server_io: S,
) -> Result<()> {
    let host_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)?;
    let user_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)?;
    let verifier = Client(host_key.public_key().clone());
    let (tx, rx) = oneshot::channel();
    let fixture = Server {
        client: user_key.public_key().clone(),
        opened: Some(tx),
    };
    let mut config = server::Config::default();
    config.keys.push(host_key);
    let (server, client) = tokio::join!(
        server::run_stream(Arc::new(config), server_io, fixture),
        client::connect_stream(Arc::new(client::Config::default()), client_io, verifier)
    );
    let server = server?;
    let disconnect = server.handle();
    let task = tokio::spawn(server);
    let mut client = client?;
    ensure!(
        client
            .authenticate_publickey(
                "probe",
                PrivateKeyWithHashAlg::new(Arc::new(user_key), None)
            )
            .await?
            .success()
    );
    let channel = client.channel_open_session().await?;
    channel.exec(true, "winc-server").await?;
    let ((read, write), server_bridge) = bridge(rx.await?.into_stream());
    let service =
        spawn_blocking(move || remote::serve(SyncIoBridge::new(read), SyncIoBridge::new(write)));
    let ((read, write), client_bridge) = bridge(channel.into_stream());
    let path = root.join("ssh.txt");
    fs::write(&path, "原文")?;
    let target = Target::new("probe@127.0.0.1").unwrap();
    let remote_path = winc_backend::virtual_path(&target, path.as_os_str().as_encoded_bytes());
    let registered = target.clone();
    let (edited, ready) = oneshot::channel();
    let (lost, closed) = std::sync::mpsc::channel();
    let editor = spawn_blocking(move || -> Result<()> {
        let connection =
            remote::Connection::over(SyncIoBridge::new(read), SyncIoBridge::new(write))?;
        connection.on_close(move || {
            let _ = lost.send(());
        });
        remote::register(registered.clone(), connection);
        let result = (|| -> Result<()> {
            let mut doc =
                Document::open(DocumentId(2), remote_path).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            doc.execute(Command::Insert("已保存".into()), 30, 4);
            doc.save().context("在线保存")?;
            ensure!(!doc.is_dirty());
            doc.execute(Command::Insert("未保存".into()), 30, 4);
            let _ = edited.send(());
            closed.recv_timeout(super::LIMIT)?;
            ensure!(doc.save().is_err(), "断线时误报保存成功");
            ensure!(
                doc.is_dirty()
                    && doc.format_source().map_err(anyhow::Error::msg)? == "已保存未保存原文"
            );
            doc.execute(Command::Undo, 30, 4);
            ensure!(doc.format_source().map_err(anyhow::Error::msg)? == "已保存原文");
            Ok(())
        })();
        remote::disconnect(&registered);
        result
    });
    let changed = ready.await.is_ok();
    let _ = disconnect
        .disconnect(Disconnect::ByApplication, "fixture".into(), "".into())
        .await;
    editor.await??;
    ensure!(changed && fs::read_to_string(path)? == "已保存原文");
    service.await??;
    let _ = task.await?;
    for bridge in [server_bridge, client_bridge] {
        if let Err(error) = bridge.await? {
            ensure!(
                error.kind() == std::io::ErrorKind::BrokenPipe,
                "断线后的通道错误 {error}"
            );
        }
    }
    Ok(())
}

// russh 的 ChannelStream 析构会调度异步关闭。让 Tokio 任务持有它，Winc 的普通线程只拿到内存管道。
fn bridge(
    mut channel: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
) -> (
    (
        impl AsyncRead + Unpin + Send,
        impl AsyncWrite + Unpin + Send,
    ),
    tokio::task::JoinHandle<std::io::Result<(u64, u64)>>,
) {
    let (mut net, io) = tokio::io::duplex(65536);
    let task =
        tokio::spawn(async move { tokio::io::copy_bidirectional(&mut channel, &mut net).await });
    (tokio::io::split(io), task)
}
