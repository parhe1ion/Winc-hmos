//! 和桌面端一样，经 winc-pty 辅助进程运行程序并接收终端画面。
use anyhow::{Result, bail, ensure};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
use winc_pty::{
    client::{Client, Poll},
    protocol::{FromHelper, MAGIC, Size, ToHelper, VERSION},
};

fn size(cols: u16, rows: u16) -> Size {
    Size {
        cols,
        rows,
        width: cols * 8,
        height: rows * 16,
    }
}

pub fn probe(root: &Path, helper: &Path, shell: bool) -> Result<()> {
    let program = if shell { Path::new("/bin/sh") } else { helper };
    let client = Client::start(&helper.with_file_name("winc-pty"), || {})?;
    let tab = 1;
    let start = Instant::now();
    let mut stage = 0;
    let input = |line: &[u8]| {
        client.send(&ToHelper::Input {
            tab,
            bytes: line.to_vec(),
            rest: 0,
        })
    };
    while start.elapsed() < super::LIMIT {
        let msg = match client.poll() {
            Poll::Empty => {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            Poll::Closed if stage == 4 => return Ok(()),
            Poll::Closed => bail!("终端提前关闭，阶段 {stage}"),
            Poll::Message(msg) => msg,
        };
        match msg {
            FromHelper::Hello { magic, version, .. } => {
                ensure!(magic == MAGIC && version == VERSION);
                client.send(&ToHelper::Spawn {
                    tab,
                    program: Some(program.as_os_str().as_encoded_bytes().to_vec()),
                    args: if shell { vec![] } else { vec![b"tty".to_vec()] },
                    login: false,
                    cwd: root.as_os_str().as_encoded_bytes().to_vec(),
                    env: vec![(
                        b"HOME".to_vec(),
                        root.as_os_str().as_encoded_bytes().to_vec(),
                    )],
                    scrollback: 100,
                    size: size(80, 24),
                    integration: None,
                    banner: vec![],
                    replay: vec![],
                    record: None,
                });
                if shell {
                    input(b"echo winc-shell\r");
                } else {
                    input(b"alpha\r");
                }
                stage = 1;
            }
            FromHelper::Frame { frame, .. } => {
                client.send(&ToHelper::Credit { tab });
                let shows =
                    |needle: &str| frame.lines.iter().any(|(_, line)| line.trimmed() == needle);
                if shell && stage == 1 && shows("winc-shell") {
                    input(b"exit 0\r");
                    stage = 3;
                } else if stage == 1 && shows("80x24 alpha") {
                    client.send(&ToHelper::Resize {
                        tab,
                        size: size(123, 41),
                    });
                    input(b"beta\r");
                    stage = 2;
                } else if stage == 2
                    && frame.cols == 123
                    && frame.rows == 41
                    && shows("123x41 beta")
                {
                    input(&[3]);
                    stage = 3;
                }
            }
            FromHelper::Exited { signal, code, .. } => {
                let expected = if shell {
                    code == 0 && signal.is_none()
                } else {
                    signal == Some(libc::SIGINT as u8)
                };
                ensure!(stage == 3 && expected, "终端退出异常 {signal:?} {code}");
                client.send(&ToHelper::Close { tab });
                stage = 4;
            }
            FromHelper::Failed { error, .. } => bail!("终端启动失败 {error}"),
            _ => {}
        }
    }
    bail!("终端超时，阶段 {stage}")
}
