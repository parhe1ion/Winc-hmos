//! 鸿蒙安装包没有桌面程序旁的资源目录。把本地构建的远端服务程序编入签名库。
use std::env;
use std::path::PathBuf;

#[allow(
    clippy::disallowed_methods,
    reason = "构建脚本只读本机的打包资源，生成文件写入 Cargo 的输出目录"
)]
fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("ohos") {
        return Ok(());
    }
    println!("cargo:rerun-if-env-changed=WINC_SERVER_DIR");
    println!("cargo:rerun-if-env-changed=WINC_REMOTE_SERVERS");
    let mut source = String::from("&[\n");
    if env::var("WINC_REMOTE_SERVERS")
        .unwrap_or_default()
        .trim()
        .is_empty()
    {
        let offline = env::var_os("WINC_SERVER_DIR").filter(|dir| !dir.is_empty());
        let root = offline.as_ref().map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/remote-server"),
            PathBuf::from,
        );
        println!("cargo:rerun-if-changed={}", root.display());
        if root.is_dir() {
            // xtask 完整构建会列出当前可生成的程序，离线目录由打包者选择。
            let list = root.join("built.txt");
            let built = (offline.is_none() && list.is_file())
                .then(|| std::fs::read_to_string(list))
                .transpose()?;
            let mut entries = std::fs::read_dir(&root)?.collect::<Result<Vec<_>, _>>()?;
            entries.sort_by_key(std::fs::DirEntry::file_name);
            for entry in entries {
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                let Some(system) = name.strip_prefix("winc-server-") else {
                    continue;
                };
                if built
                    .as_ref()
                    .is_some_and(|s| !s.lines().any(|line| line == name))
                {
                    continue;
                }
                if entry.file_type()?.is_file() {
                    let path = entry.path().canonicalize()?;
                    source.push_str(&format!(
                        "({system:?}, include_bytes!({path:?}) as &[u8]),\n"
                    ));
                }
            }
        }
    }
    source.push_str("]\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("servers.rs"), source)
}
