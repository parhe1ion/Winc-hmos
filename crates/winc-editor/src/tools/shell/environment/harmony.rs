//! 鸿蒙 PC 图形应用从用户主目录加载 `HiShell` 的 zsh 配置，补充常见工具目录。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::super::{find_in_path, path_value, value_of};
use super::{SHELL_TIMEOUT, Vars, login_shell};

pub(super) fn resolve(inherited: Vars) -> Vars {
    let mut vars = login(&inherited).unwrap_or_else(|error| {
        eprintln!("winc: 无法取得 HiShell 环境（{error}），使用应用环境和常用工具目录");
        inherited
    });
    complete_path(&mut vars);
    vars
}

fn home(vars: &Vars) -> Option<&Path> {
    value_of(vars, "HOME", false)
        .map(Path::new)
        .filter(|dir| dir.is_absolute())
}

fn login(inherited: &Vars) -> Result<Vars, String> {
    // 应用可能以 /bin/sh 为 SHELL，初始工作目录也可能无法读取，导致 zsh 启动脚本失败。
    let home = home(inherited).ok_or("缺少用户主目录")?;
    let shell = find_in_path("zsh", path_value(inherited, false))
        .or_else(|| find_in_path("zsh", Some(OsStr::new("/usr/bin:/bin"))))
        .or_else(|| {
            value_of(inherited, "SHELL", false)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        })
        .ok_or("未找到登录 shell")?;
    let mut command = Command::new(&shell);
    command
        .current_dir(home)
        .env_clear()
        .envs(inherited.iter().map(|(key, value)| (key, value)))
        .env_remove("TERM")
        .env("SHELL", shell);
    login_shell(command, SHELL_TIMEOUT)
}

/// 只用绝对路径，防止 Git 在项目目录中按名称启动 ssh 时误用项目自带的程序。
fn complete_path(vars: &mut Vars) {
    let mut paths: Vec<_> = path_value(vars, false)
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| dir.is_absolute())
        .collect();
    let mut append = |dir: PathBuf| {
        if !paths.contains(&dir) && dir.is_dir() && std::env::join_paths([&dir]).is_ok() {
            paths.push(dir);
        }
    };
    if let Some(home) = home(vars) {
        for dir in [".harmonybrew/bin", ".local/bin", "bin"] {
            append(home.join(dir));
        }
    }
    for dir in ["/usr/local/bin", "/usr/bin", "/bin", "/system/bin"] {
        append(PathBuf::from(dir));
    }
    if let Ok(path) = std::env::join_paths(paths) {
        vars.retain(|(key, _)| key != "PATH");
        vars.push(("PATH".into(), path));
    }
}
