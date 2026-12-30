//! 系统选择器与桌面 Git、SSH 对话框之间的文件授权。

use super::*;
use std::fs;
use std::os::unix::fs::symlink;
use winc_keymap::Action;

fn window() -> Embedded {
    Embedded::new(
        Config {
            git_enabled: Some(true),
            remote_enabled: Some(true),
            ..Config::default()
        },
        None,
        FontSet::default(),
    )
    .unwrap()
}

#[test]
fn switching_local_projects_closes_the_previous_projects_terminal() {
    use crate::app::terminal::TermTab;

    let temp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    let one = base.join("one");
    let two = base.join("two");
    fs::create_dir(&one).unwrap();
    fs::create_dir(&two).unwrap();
    let mut host = window();
    host.authorize(&base, true);
    host.folder(&one).unwrap();
    let tab = TermTab::new(41, host.app.terminal_size());
    host.app.terminal.tabs.push(tab);
    assert!(!host.forget());
    host.folder(&one).unwrap();
    assert!(host.app.has_local_terminal());
    host.folder(&two).unwrap();
    host.pump();
    assert_eq!(host.editor().root(), Some(two.as_path()));
    assert!(host.app.terminal.tabs.is_empty());
    assert!(host.forget());
}

#[test]
fn linked_worktree_needs_access_to_its_git_directory_and_common_directory() {
    let temp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    let main = base.join("main");
    let linked = base.join("linked");
    fs::create_dir(&main).unwrap();
    let mut host = window();
    let Ok(git) = winc_editor::git::Git::find(host.app.format.formatter.shell()) else {
        assert!(std::env::var_os("CI").is_none(), "CI 上必须能运行 git");
        return;
    };
    git.init(&main).unwrap();
    git.operate(
        &main,
        &[
            "-c",
            "user.name=Winc",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "--no-gpg-sign",
            "-m",
            "Initial",
        ],
    )
    .unwrap();
    git.operate(&main, &["worktree", "add", "--detach", "../linked"])
        .unwrap();

    // 只选择附属工作树不能顺着 gitdir 指针读主仓库。
    host.authorize(&linked, true);
    host.folder(&linked).unwrap();
    assert!(host.app.git.root.is_none());
    assert!(host.app.discover_file_repo(&linked.join("test")).is_none());
    let metadata = main.join(".git/worktrees/linked");
    host.authorize(&metadata, true);
    host.app.git_folder_changed();
    assert!(host.app.git.root.is_none());

    // 同一授权根内的工作树可用，Git 写入的相对 commondir 也能正常解析。
    host.authorize(&base, true);
    host.app.git_folder_changed();
    assert_eq!(host.app.git.root.as_ref(), Some(&linked));
    let until = Instant::now() + Duration::from_secs(10);
    while host.app.git.status.is_none() && Instant::now() < until {
        host.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(host.app.git.status.is_some());

    let tag = |host: &mut Embedded, name: &str| {
        host.app.git_new_tag(name, "", "HEAD".to_owned());
        assert!(host.app.git.branch.running.is_some());
        let until = Instant::now() + Duration::from_secs(5);
        while host.app.git.branch.running.is_some() && Instant::now() < until {
            host.pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(host.app.git.branch.running.is_none());
        git.tags(&main, &Default::default()).unwrap()
    };
    assert_eq!(tag(&mut host, "allowed"), ["allowed"]);

    // 授权范围内的链接也不能作为指针文件使用。
    let common = metadata.join("commondir");
    let actual = metadata.join("actual");
    fs::rename(&common, &actual).unwrap();
    symlink(&actual, &common).unwrap();
    assert_eq!(tag(&mut host, "blocked"), ["allowed"]);
    host.app.git_rediscover();
    assert!(host.app.git.root.is_none());
    fs::remove_file(&common).unwrap();
    fs::rename(&actual, &common).unwrap();
    host.app.git_rediscover();
    assert_eq!(host.app.git.root.as_ref(), Some(&linked));
    fs::write(
        linked.join(".git"),
        "gitdir: ../main/.git/worktrees/linked \n",
    )
    .unwrap();
    host.app.git_rediscover();
    assert!(host.app.git.root.is_none());
    fs::write(
        linked.join(".git"),
        "gitdir: ../main/.git/worktrees/linked\n",
    )
    .unwrap();
    host.app.git_rediscover();
    assert_eq!(host.app.git.root.as_ref(), Some(&linked));
    fs::write(linked.join(".git"), "gitdir: ../alias\n").unwrap();
    symlink(&metadata, base.join("alias")).unwrap();
    host.app.git_rediscover();
    assert!(host.app.git.root.is_none());
}

#[test]
fn key_picker_fills_the_ssh_form_without_opening_the_file() {
    let temp = tempfile::tempdir().unwrap();
    let dir = fs::canonicalize(temp.path()).unwrap();
    let key = dir.join("identity");
    fs::write(&key, "test").unwrap();
    let mut window = window();
    let count = window.editor().documents.len();
    window.app.open_connect_dialog("fixture.invalid", "", false);
    window.app.pick(Pick::KeyFile);
    assert!(matches!(window.file_panel(), Some(FilePanel::File)));
    window.authorize(&key, false);
    window.picked(Some(key.clone())).unwrap();
    let dialog = window.app.overlays.form_dialog.as_ref().unwrap();
    assert_eq!(dialog.third.text(), key.to_str().unwrap());
    assert_eq!(window.editor().documents.len(), count);
    assert!(window.folder(&dir).is_err());
}

#[test]
fn queued_directory_checks_observe_replaced_links_and_revoked_access() {
    let temp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    let parent = base.join("parent");
    let outside = base.join("outside");
    let dest = parent.join("repo");
    fs::create_dir(&parent).unwrap();
    fs::create_dir(&outside).unwrap();
    let mut window = window();
    window.authorize(&parent, true);
    let access = window.app.host.as_ref().unwrap();
    assert!(access.folder_check(&dest, true)());
    assert!(!access.folder_check(&outside, false)());
    let queued = access.folder_check(&dest, true);
    symlink(&outside, &dest).unwrap();
    assert!(!queued());
    fs::remove_file(&dest).unwrap();
    let queued = access.folder_check(&dest, true);
    assert!(window.forget());
    assert!(!queued());
}

#[test]
fn clone_requires_a_folder_and_rechecks_the_target_before_git_runs() {
    let temp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    let parent = base.join("克隆目录");
    fs::create_dir(&parent).unwrap();
    let outside = base.join("outside");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, parent.join("linked")).unwrap();
    let mut window = window();
    window.app.run_action(Action::GitClone);
    let dialog = window.app.overlays.form_dialog.as_mut().unwrap();
    dialog.name.set_text("ssh://example.invalid/linked.git");
    let plan = |host: &Embedded| {
        host.app
            .form_plan(host.app.overlays.form_dialog.as_ref().unwrap())
    };
    assert!(!plan(&window).enabled);
    assert!(plan(&window).problem.is_none());
    assert!(plan(&window).dir.is_none());
    window.app.pick(Pick::WorktreeFolder);
    assert!(matches!(window.file_panel(), Some(FilePanel::Folder)));
    window.picked(None).unwrap();
    assert!(!plan(&window).enabled);
    assert!(plan(&window).problem.is_none());
    window.app.pick(Pick::WorktreeFolder);
    assert!(window.picked(Some(parent.clone())).is_err());
    window.app.pick(Pick::WorktreeFolder);
    window.authorize(&parent, true);
    window.picked(Some(parent.clone())).unwrap();
    assert!(window.folder(&parent.join("linked")).is_err());
    let until = Instant::now() + Duration::from_secs(5);
    while plan(&window).enabled && Instant::now() < until {
        window.pump();
        std::thread::yield_now();
    }
    assert!(!plan(&window).enabled);
    assert_eq!(
        plan(&window).problem_in,
        Some(winc_layout::DialogPart::Change)
    );
    assert!(plan(&window).problem.is_some());
    assert!(fs::read_dir(&outside).unwrap().next().is_none());
    fs::remove_file(parent.join("linked")).unwrap();
    window.app.pick(Pick::WorktreeFolder);
    window.picked(Some(parent)).unwrap();
    assert!(plan(&window).enabled);
    assert!(plan(&window).problem.is_none());
    assert!(window.forget());
    assert!(!plan(&window).enabled);
    assert_eq!(
        plan(&window).problem_in,
        Some(winc_layout::DialogPart::Change)
    );
}

#[test]
fn clone_opens_in_the_same_window_and_revoking_the_parent_closes_the_repository() {
    let temp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    let mut host = window();
    let source = base.join("source");
    let parent = base.join("克隆 目标");
    let current = base.join("open");
    for dir in [&source, &parent, &current] {
        fs::create_dir(dir).unwrap();
    }
    let Ok(git) = winc_editor::git::Git::find(host.app.format.formatter.shell()) else {
        assert!(std::env::var_os("CI").is_none(), "CI 上必须能运行 git");
        return;
    };
    git.init(&source).unwrap();
    host.authorize(&current, true);
    host.folder(&current).unwrap();
    host.app.run_action(Action::GitClone);
    let dialog = host.app.overlays.form_dialog.as_mut().unwrap();
    dialog.name.set_text(source.to_str().unwrap());
    let dialog = host.app.overlays.form_dialog.as_ref().unwrap();
    assert!(!host.app.form_plan(dialog).enabled);
    host.app.pick(Pick::WorktreeFolder);
    host.authorize(&parent, true);
    host.picked(Some(parent.clone())).unwrap();
    host.app.submit_form_dialog();
    let dest = parent.join("source");
    let until = Instant::now() + Duration::from_secs(15);
    while host.app.git.status.is_none() && Instant::now() < until {
        host.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(dest.join(".git/HEAD").is_file());
    assert_eq!(host.editor().root(), Some(dest.as_path()));
    assert_eq!(host.app.git.root.as_deref(), Some(dest.as_path()));
    assert!(host.app.git.status.as_ref().unwrap().entries.is_empty());
    assert!(host.forget());
    assert!(host.app.git.root.is_none());
    assert!(host.folder(&dest).is_err());
}
