//! 登录 shell 环境的测试：只取两个标记之间的内容、丢弃 shell 自身的状态变量，以及超时与
//! 缺少标记时的失败。

use super::*;
#[cfg(unix)]
use crate::test_util::scratch;
#[cfg(unix)]
use crate::tools::format::tests::{TOOL_TIMEOUT, fake_tool};

#[test]
fn only_what_is_between_the_markers_counts() {
    let output = format!(
        "Welcome!\n{MARKER}PATH=/opt/homebrew/bin:/usr/bin\0LANG=zh_CN.UTF-8\0\
             MULTI=a\nb\0PWD=/tmp\0SHLVL=2\0=broken\0{MARKER}bye\n"
    );
    let vars = parse(output.as_bytes()).unwrap();
    let get = |name: &str| {
        vars.iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.to_string_lossy().into_owned())
    };
    assert_eq!(get("PATH").as_deref(), Some("/opt/homebrew/bin:/usr/bin"));
    assert_eq!(get("LANG").as_deref(), Some("zh_CN.UTF-8"));
    // 值中含换行不会被拆错；shell 自身的状态变量被排除。
    assert_eq!(get("MULTI").as_deref(), Some("a\nb"));
    assert_eq!((get("PWD"), get("SHLVL")), (None, None));
    assert_eq!(vars.len(), 3);

    assert!(parse(b"no markers").is_none());
    assert!(
        parse(format!("{MARKER}A=1\0{MARKER}").as_bytes()).is_none(),
        "没有 PATH 不算数"
    );
}

#[cfg(unix)]
#[test]
fn a_fake_login_shell_is_asked_and_waited_for() {
    // 假的 shell：像 `.zshrc` 那样先打印几行，再用 `sh` 执行传入的脚本，避免运行用户
    // 真正的 shell。
    let dir = scratch("environment");
    let shell = fake_tool(
        &dir,
        "shell",
        "echo 'Last login: today'\nexec /bin/sh -c \"$4\"",
    );
    // 这里不测超时（下面的 `stuck` 测），按模拟工具给足时间。
    let vars = login_shell(Command::new(shell), TOOL_TIMEOUT).unwrap();
    let get = |name: &str| vars.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    assert_eq!(get("PATH"), std::env::var_os("PATH"));
    assert_eq!(get("WINC_RESOLVING_ENVIRONMENT"), None);

    // 一直不退出的 shell（例如 `.zshrc` 在等待输入，或用 `exec` 启动了交互式程序）：
    // 到时间即放弃。
    let stuck = fake_tool(&dir, "stuck", "sleep 30");
    let started = std::time::Instant::now();
    assert!(login_shell(Command::new(stuck), Duration::from_millis(300)).is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
    // 只打印了其他内容，没有打印环境：应返回错误。
    let odd = fake_tool(&dir, "odd", "echo hello");
    assert!(login_shell(Command::new(odd), SHELL_TIMEOUT).is_err());
}

#[test]
fn fnm_path_respects_fnm_dir_order_and_deduplicates() {
    let make_vars = |pairs: &[(&str, &str)]| -> Vars {
        pairs
            .iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v)))
            .collect()
    };
    let path_of = |vars: &Vars| -> String {
        super::super::value_of(vars, "PATH", true)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };

    // 显式设置非空 FNM_DIR 时只查该目录，不回退到历史残留的 APPDATA\fnm。
    let mut vars = make_vars(&[
        ("Path", r"C:\Windows\System32;"),
        ("FNM_DIR", r"D:\custom-fnm"),
        ("APPDATA", r"C:\Users\alice\AppData\Roaming"),
    ]);
    let appdata_default = Path::new(r"C:\Users\alice\AppData\Roaming")
        .join("fnm")
        .join("aliases")
        .join("default");
    add_fnm_with(&mut vars, |dir| dir == appdata_default);
    assert_eq!(path_of(&vars), r"C:\Windows\System32;");

    // FNM_DIR 为空时按 APPDATA\fnm -> USERPROFILE\.fnm 查找，且不产生多余的 `;;`。
    let mut vars = make_vars(&[
        ("Path", r"C:\Windows\System32;"),
        ("FNM_DIR", ""),
        ("APPDATA", r"C:\Users\alice\AppData\Roaming"),
        ("USERPROFILE", r"C:\Users\alice"),
    ]);
    add_fnm_with(&mut vars, |dir| dir == appdata_default);
    assert_eq!(
        path_of(&vars),
        format!(r"C:\Windows\System32;{}", appdata_default.display())
    );

    // 已在 PATH 中（不同大小写、带引号与末尾斜杠）时不重复追加；PATH 为空时不带前导 `;`。
    let mut vars = make_vars(&[
        (
            "Path",
            &format!(r#""{}\""#, appdata_default.display()).to_uppercase(),
        ),
        ("APPDATA", r"C:\Users\alice\AppData\Roaming"),
    ]);
    let before = path_of(&vars);
    add_fnm_with(&mut vars, |dir| dir == appdata_default);
    assert_eq!(path_of(&vars), before);

    let mut empty_path = make_vars(&[("Path", ""), ("USERPROFILE", r"C:\Users\alice")]);
    let legacy = Path::new(r"C:\Users\alice")
        .join(".fnm")
        .join("aliases")
        .join("default");
    add_fnm_with(&mut empty_path, |dir| dir == legacy);
    assert_eq!(path_of(&empty_path), legacy.display().to_string());
}

#[cfg(unix)]
#[test]
fn harmony_git_and_ssh_use_the_same_login_path_before_fallbacks() {
    use crate::git::Git;
    use crate::shell::Shell;

    let dir = scratch("harmony-login");
    let bin = dir.join("系统工具");
    let custom = dir.join("自定义 目录");
    let brew = dir.join(".harmonybrew/bin");
    std::fs::write(dir.join("home-marker"), "").unwrap();
    fake_tool(
        &bin,
        "zsh",
        r#"test -f home-marker && test "$SHELL" = "$HOME/系统工具/zsh" || exit 1
test "$1:$2:$3" = "-i:-l:-c" || exit 1
export PATH=".:tools::$HOME/自定义 目录:$HOME/.harmonybrew/bin"
export SSH_AUTH_SOCK="$HOME/agent"
exec /bin/sh -c "$4""#,
    );
    fake_tool(&custom, "git", "exec ssh -V");
    fake_tool(
        &custom,
        "ssh",
        r#"test "$SSH_AUTH_SOCK" = "$HOME/agent" && echo 'git version 2.98.0'"#,
    );
    let alternative = fake_tool(&brew, "git", "echo 'git version 2.55.0'");
    fake_tool(&brew, "ssh", "exit 1");

    let vars = harmony::resolve(vec![
        ("PATH".into(), bin.into()),
        ("HOME".into(), dir.clone().into()),
        ("TERM".into(), "ansi".into()),
        ("SHELL".into(), "/bin/sh".into()),
    ]);
    let shell = Shell::with_vars(vars);
    let paths: Vec<_> = std::env::split_paths(&shell.path_now().unwrap()).collect();
    assert_eq!(paths.first(), Some(&custom));
    assert!(paths.iter().all(|dir| dir.is_absolute()));
    assert_eq!(paths.iter().filter(|p| **p == brew).count(), 1);
    assert_eq!(shell.find("ssh"), Some(custom.join("ssh")));
    assert_eq!(shell.peek("git"), Some(Some(custom.join("git"))));
    let git = Git::find(&shell).unwrap();
    assert_eq!(git.version(&dir, &Default::default()), Some((2, 98)));
    let configured = Git::find_with(&shell, alternative.to_str()).unwrap();
    assert_eq!(configured.version(&dir, &Default::default()), Some((2, 55)));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn harmony_falls_back_when_startup_scripts_fail_or_omit_user_tools() {
    let dir = scratch("harmony-fallback");
    let bin = dir.join("system");
    let brew = dir.join(".harmonybrew/bin");
    let git = fake_tool(&brew, "git", "exit 0");
    for script in [
        "exit 1",
        r#"export PATH="$HOME/system"; exec /bin/sh -c "$4""#,
    ] {
        fake_tool(&bin, "zsh", script);
        let vars = harmony::resolve(vec![
            ("PATH".into(), bin.clone().into()),
            ("HOME".into(), dir.clone().into()),
        ]);
        let shell = crate::shell::Shell::with_vars(vars);
        assert_eq!(shell.find("git").as_deref(), Some(git.as_path()));
        let path = shell.path_now().unwrap();
        let paths: Vec<_> = std::env::split_paths(&path).collect();
        assert!(paths.contains(&brew));
        assert!(paths.contains(&PathBuf::from("/usr/bin")));
        assert!(!paths.contains(&dir.join(".local/bin")));
    }
    std::fs::remove_dir_all(dir).unwrap();
}
