//! 随包测试工具。仅接受预定义的本地测试命令。
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};
use winc_editor::format::json::{JsonFormatOptions, JsonStreamFormatter};

fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("fmt") => {
            let mut formatter = JsonStreamFormatter::new(
                io::stdout(),
                JsonFormatOptions {
                    indent: "  ",
                    newline: "\n",
                    compact: false,
                },
            );
            let mut bytes = Vec::new();
            io::stdin().take(65536).read_to_end(&mut bytes)?;
            formatter
                .push(&bytes)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            formatter
                .finish()
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        }
        Some("lsp") | Some("plugin") => serve()?,
        Some("tty") => {
            for input in io::stdin().lock().lines() {
                let mut size = libc::winsize {
                    ws_row: 0,
                    ws_col: 0,
                    ws_xpixel: 0,
                    ws_ypixel: 0,
                };
                // SAFETY: fd 0 来自伪终端，size 可写。
                if unsafe { libc::ioctl(0, libc::TIOCGWINSZ, &mut size) } < 0 {
                    return Err(io::Error::last_os_error().into());
                }
                println!("{}x{} {}", size.ws_col, size.ws_row, input?);
            }
        }
        Some("hang") => {
            let mut pid = std::fs::File::create_new("hang.pid")?;
            write!(pid, "{}", std::process::id())?;
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
        _ => bail!("不支持的测试命令"),
    }
    Ok(())
}

fn serve() -> Result<()> {
    let mut input = io::stdin().lock();
    let mut hover = None;
    let mut cancelled = false;
    // 本夹具使用 winc-lsp 写出的单行 Content-Length 帧头。
    loop {
        let mut header = String::new();
        if input.read_line(&mut header)? == 0 {
            return Ok(());
        }
        let length = header
            .trim()
            .strip_prefix("Content-Length: ")
            .unwrap_or("")
            .parse::<usize>()?;
        ensure!(length <= 65536);
        header.clear();
        input.read_line(&mut header)?;
        ensure!(header == "\r\n");
        let mut bytes = vec![0; length];
        input.read_exact(&mut bytes)?;
        let message: Value = serde_json::from_slice(&bytes)?;
        let params = &message["params"];
        let method = message["method"].as_str().unwrap_or_default();
        let response = match method {
            "initialize" => {
                json!({"id":message["id"],"result":{"capabilities":{"textDocumentSync":1,"completionProvider":{},"hoverProvider":true}}})
            }
            "textDocument/didOpen" => {
                let doc = &params["textDocument"];
                let Err(error) = serde_json::from_str::<Value>(doc["text"].as_str().unwrap_or(""))
                else {
                    bail!("预期收到待补全的 JSON 文档")
                };
                json!({"method":"textDocument/publishDiagnostics","params":{
                    "uri":doc["uri"],"version":doc["version"],"diagnostics":[{
                        "range":{"start":{"line":0,"character":0},"end":{"line":0,"character":3}},
                        "severity":1,"source":"json","message":error.to_string()}]}})
            }
            "textDocument/completion" => json!({"id":message["id"],"result":[{"label":"true"}]}),
            // 故意不应答，要求客户端在超时后主动取消同一个请求。
            "textDocument/hover" => {
                hover = message["id"].as_u64();
                continue;
            }
            "$/cancelRequest" => {
                ensure!(hover.is_some() && params["id"].as_u64() == hover);
                cancelled = true;
                continue;
            }
            "shutdown" => {
                ensure!(cancelled, "缺少悬停请求的取消通知");
                json!({"id":message["id"],"result":null})
            }
            "exit" => return Ok(()),
            "winc/initialize" if params["protocol"] == 1 && params["plugin"] == "probe" => {
                json!({"method":"winc/notify","params":{"message":params["settings"]["cycle"]}})
            }
            _ => continue,
        };
        let mut response = response;
        response["jsonrpc"] = json!("2.0");
        let body = response.to_string();
        write!(io::stdout(), "Content-Length: {}\r\n\r\n{body}", body.len())?;
        io::stdout().flush()?;
    }
}
