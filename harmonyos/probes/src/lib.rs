//! 只在临时主机工程或独立 HAP 的应用沙箱中运行。
mod ssh;
mod tty;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use winc_editor::{
    Command as Edit, Document, DocumentId,
    format::{Cancel, Formatter, Job, Plan},
};
use winc_lsp::{
    Client, CompletionTrigger, Event, Incoming, Launch, Peer, Position, Request, Response, Setup,
};

const LIMIT: Duration = Duration::from_secs(4);

pub fn run(base: &Path, helper: &Path, report: impl Fn(&str)) -> Result<bool> {
    fs::create_dir_all(base)?;
    let work = base.join(format!("winc-tools-{}", std::process::id()));
    fs::create_dir(&work)?;
    for (name, args) in [
        ("git", &["--version"][..]),
        ("ssh", &["-V"][..]),
        ("sh", &["-c", "echo shell"][..]),
        ("/bin/sh", &["-c", "echo shell"][..]),
    ] {
        let result = cli(&work, name, args);
        let status = match result {
            Ok(output) => output.to_string(),
            Err(e) => e.to_string(),
        };
        report(&format!("CLI {name} {status}"));
    }
    let mut all = true;
    let mut test = |name: &str, probe: &dyn Fn() -> Result<()>| {
        let start = Instant::now();
        let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(probe)) {
            Ok(Ok(())) => "PASS".to_string(),
            Ok(Err(e)) => format!("FAIL {e:#}"),
            Err(_) => "FAIL panic".to_string(),
        };
        all &= result == "PASS";
        report(&format!(
            "{name} {}ms {result}",
            start.elapsed().as_millis()
        ));
    };
    test("format-undo", &|| format_file(&work, helper, false));
    test("format-timeout", &|| format_file(&work, helper, true));
    test("git-status-diff", &|| git(&work));
    test("lsp", &|| lsp(&work, helper));
    test("pty", &|| tty::probe(&work, helper, false));
    test("pty-shell", &|| tty::probe(&work, helper, true));
    test("ssh-memory", &|| ssh::probe(&work, false));
    test("ssh-localhost", &|| ssh::probe(&work, true));
    test("plugin-restart", &|| plugin(helper));
    test("cleanup", &|| Ok(fs::remove_dir_all(&work)?));
    Ok(all)
}

fn cli(root: &Path, program: &str, args: &[&str]) -> Result<std::process::ExitStatus> {
    use std::process::Stdio;
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(root)
        .env("HOME", root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn()?;
    let start = Instant::now();
    while start.elapsed() < LIMIT {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    child.wait()?;
    bail!("命令超时")
}

fn format_file(root: &Path, helper: &Path, timeout: bool) -> Result<()> {
    let json = r#"{"中文":9007199254740993,"a":false}"#;
    let mut doc = Document::from_text(DocumentId(1), json);
    let sent = doc.format_source().map_err(anyhow::Error::msg)?;
    let cmd = format!(
        "\"{}\" {}",
        helper.display(),
        if timeout { "hang" } else { "fmt" }
    );
    let plan = Plan::new(
        winc_syntax::detect("file.json"),
        &root.join("file.json"),
        Some(root),
        Some(&cmd),
    )
    .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let job = Job {
        plan,
        text: sent.clone(),
        line_ending: doc.line_ending,
        timeout: if timeout {
            Duration::from_millis(600)
        } else {
            LIMIT
        },
    };
    let started = Instant::now();
    let output = Formatter::with_vars(vec![]).run(job, &Cancel::default());
    if timeout {
        let pid: i32 = fs::read_to_string(root.join("hang.pid"))
            .with_context(|| format!("工具未启动 {output:?}"))?
            .parse()?;
        ensure!(
            output.is_err()
                && started.elapsed() >= Duration::from_millis(500)
                && started.elapsed() < LIMIT
        );
        // SAFETY: 仅查询本次夹具子进程，不发送信号。
        ensure!(
            pid > 0
                && unsafe { libc::kill(pid, 0) } == -1
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH),
            "子进程未回收"
        );
    } else {
        let changes = output.map_err(|e| anyhow::anyhow!("{e:?}"))?.changes;
        doc.apply_formatted(&sent, changes.clone(), 0)
            .context("应用修改失败")?;
        let after = doc.format_source().map_err(anyhow::Error::msg)?.to_string();
        ensure!(
            after.trim_end() == "{\n  \"中文\": 9007199254740993,\n  \"a\": false\n}",
            "格式化结果 {after:?}"
        );
        ensure!(
            doc.apply_formatted(&sent, changes, 0).is_none(),
            "过期结果覆盖文档"
        );
        doc.execute(Edit::Undo, 30, 4);
        ensure!(doc.format_source().map_err(anyhow::Error::msg)? == sent);
    }
    Ok(())
}

fn git(root: &Path) -> Result<()> {
    use gix::status::{Item, index_worktree::iter::Summary};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    };
    let dir = root.join("repo");
    let files: &[(&str, &[u8])] = include!("fixture.rs");
    for (path, data) in files {
        let target = dir.join(path);
        fs::create_dir_all(target.parent().unwrap())?;
        fs::write(target, data)?;
    }
    let repo = gix::open_opts(&dir, gix::open::Options::isolated())?;
    // gix 取消时允许返回部分结果。向上层展示前还要检查取消标记。
    let mut cancelled = repo
        .status(gix::progress::Discard)?
        .untracked_files(gix::status::UntrackedFiles::None)
        .should_interrupt_owned(Arc::new(AtomicBool::new(true)))
        .into_iter(Vec::<gix::bstr::BString>::new())?;
    ensure!(cancelled.next().transpose()?.is_none(), "Git 未响应取消");
    let cancel = Arc::new(AtomicBool::new(false));
    let (stop, rx) = mpsc::channel::<()>();
    let signal = cancel.clone();
    let timer = thread::spawn(move || {
        if rx.recv_timeout(LIMIT).is_err() {
            signal.store(true, Ordering::Relaxed)
        }
    });
    let mut status = Vec::new();
    for item in repo
        .status(gix::progress::Discard)?
        .should_interrupt_owned(cancel.clone())
        .into_iter(Vec::<gix::bstr::BString>::new())?
    {
        let item = item?;
        if let Item::IndexWorktree(ref change) = item
            && let Some(summary) = change.summary()
        {
            status.push((item.location().to_string(), summary));
        }
    }
    status.sort_by(|a, b| a.0.cmp(&b.0));
    ensure!(
        status
            == [
                ("new.txt".into(), Summary::Added),
                ("tracked.txt".into(), Summary::Modified)
            ],
        "{status:?}"
    );
    let head = repo
        .head_tree()?
        .lookup_entry_by_path("tracked.txt")?
        .context("缺少已提交的文件")?
        .object()?;
    let diff = winc_core::diff::line_hunks(
        std::str::from_utf8(&head.data)?,
        &fs::read_to_string(dir.join("tracked.txt"))?,
    );
    ensure!(diff.len() == 1 && diff[0].old == (1..2) && diff[0].new == (1..2));
    let _ = stop.send(());
    timer.join().unwrap();
    ensure!(!cancel.load(Ordering::Relaxed), "Git 状态查询超时");
    Ok(())
}

fn launch(helper: &Path, name: &str) -> Launch {
    let mut command = Command::new(helper);
    command.arg(name);
    Launch::Command(command)
}

fn lsp(root: &Path, helper: &Path) -> Result<()> {
    let mut setup = Setup::local(root.to_path_buf(), None).context("项目路径无效")?;
    setup.initialize_timeout = Some(LIMIT);
    let command = launch(helper, "lsp");
    let mut client = Client::start(setup, move || Ok(command), || {})?;
    let uri = winc_lsp::file_uri(&root.join("file.json")).unwrap();
    let (mut completion, mut diagnostics, mut stop) = (false, false, false);
    let mut pending = None;
    let mut hover = None;
    let mut timed_out = false;
    let start = Instant::now();
    while start.elapsed() < LIMIT {
        for event in client.drain() {
            match event {
                Event::Ready(_) => {
                    client.did_open(uri.clone(), "json".into(), 1, ropey::Rope::from_str("tru"));
                    pending = client.request(
                        uri.clone(),
                        1,
                        Request::Completion {
                            position: Position {
                                line: 0,
                                character: 3,
                            },
                            trigger: CompletionTrigger::Invoked,
                        },
                        Duration::from_secs(2),
                    );
                    ensure!(pending.is_some());
                    hover = client.request(
                        uri.clone(),
                        1,
                        Request::Hover(Position {
                            line: 0,
                            character: 2,
                        }),
                        Duration::from_millis(150),
                    );
                    ensure!(hover.is_some());
                }
                Event::Diagnostics(d) => {
                    diagnostics = d.uri == uri
                        && d.version == Some(1)
                        && d.items.len() == 1
                        && d.items[0].source.as_deref() == Some("json")
                        && !d.items[0].message.is_empty()
                }
                Event::Response {
                    id,
                    result: Ok(Response::Completion(Some(c))),
                    ..
                } => completion = pending == Some(id) && c.items.iter().any(|i| i.label == "true"),
                Event::Response {
                    id,
                    result: Err(winc_lsp::RequestError::Timeout),
                    ..
                } => timed_out = hover == Some(id),
                Event::Stopped { error } => {
                    ensure!(
                        completion
                            && diagnostics
                            && stop
                            && error.is_none()
                            && matches!(
                                client.termination(),
                                (None | Some(winc_lsp::Failure::Exited), Some(0))
                            ),
                        "异常退出 {error:?} {:?}",
                        client.termination()
                    );
                    return Ok(());
                }
                _ => {}
            }
        }
        if completion && diagnostics && timed_out && !stop {
            client.shutdown();
            stop = true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    bail!("LSP 超时 补全 {completion} 诊断 {diagnostics} 悬停超时 {timed_out} 关闭 {stop}")
}

fn plugin(helper: &Path) -> Result<()> {
    for cycle in ["alpha", "beta"] {
        let peer = Peer::start_with(launch(helper, "plugin"), 65536, |s| s, || {})?;
        let msg = json!({"jsonrpc":"2.0","method":"winc/initialize",
            "params":{"protocol":1,"plugin":"probe","settings":{"cycle":cycle}}});
        ensure!(peer.send(msg.to_string()));
        let start = Instant::now();
        loop {
            match peer.try_recv().0 {
                Some(Incoming::Message(body)) => {
                    let reply: Value = serde_json::from_str(&body)?;
                    ensure!(
                        reply["method"] == "winc/notify" && reply["params"]["message"] == cycle
                    );
                    break;
                }
                Some(event) => bail!("插件异常 {event:?}"),
                None => {
                    ensure!(start.elapsed() < LIMIT, "插件超时");
                    thread::sleep(Duration::from_millis(10));
                }
            }
        }
        peer.close();
        ensure!(peer.exit_handle().wait(LIMIT), "插件未回收");
        ensure!(
            matches!(
                peer.try_recv().0,
                Some(Incoming::Exited(winc_lsp::Ended::Code(0)))
            ),
            "插件异常退出"
        );
    }
    Ok(())
}

#[cfg(target_env = "ohos")]
#[unsafe(no_mangle)]
pub extern "C" fn run_probe(report: extern "C" fn(*const std::ffi::c_char)) {
    let log = |line: &str| {
        if let Ok(s) = std::ffi::CString::new(line) {
            report(s.as_ptr());
        }
    };
    let base = Path::new("/data/storage/el2/base/files");
    let helper = Path::new("/data/storage/el1/bundle/libs/arm64/helper");
    log("BEGIN");
    match run(base, helper, log) {
        Ok(true) => log("END PASS"),
        Ok(false) => log("END PARTIAL"),
        Err(e) => log(&format!("END FAIL {e:#}")),
    }
}
