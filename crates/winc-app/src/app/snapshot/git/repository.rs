//! 仓库管理的测试：克隆的校验与取消。

use super::*;

/// 克隆完成前关闭对话框即取消克隆：终止 `git`，结束时只提示已取消，不按失败处理。
#[test]
fn closing_the_dialog_cancels_a_running_clone() {
    let mut app = blank_app(false);
    app.open_clone_dialog();
    let cancel = winc_editor::format::Cancel::default();
    app.git.branch.started += 1;
    app.git.branch.running = Some("克隆".into());
    app.git.branch.cancel = Some((app.git.branch.started, cancel.clone()));
    app.overlays.form_dialog.as_mut().unwrap().running = Some(app.git.branch.started);

    app.close_form_dialog();
    assert!(cancel.is_cancelled());
    assert!(
        app.git
            .branch
            .declined
            .load(std::sync::atomic::Ordering::Relaxed)
    );
    assert!(app.git.branch.cancel.is_none());
}

#[cfg(feature = "embedded")]
#[test]
fn embedded_repository_discovery_stops_at_the_granted_root() {
    let dir = sample_folder("embedded-git-bounds");
    if !make_repo(&dir) {
        return;
    }
    let child = dir.join("src");
    git_in(
        &dir,
        &[
            "config",
            "credential.helper",
            "store --file=.git/credentials",
        ],
    );
    let mut app = blank_app(false);
    app.host = Some(Default::default());
    app.config.git_enabled = Some(true);
    app.open_authorized_folder(&child).unwrap();
    assert!(app.git.root.is_none());
    assert!(app.discover_file_repo(&child.join("main.rs")).is_none());
    app.add_repository_at(dir.clone());
    assert!(app.git.repositories.is_empty());
    let link = child.join(".git");
    std::os::unix::fs::symlink(dir.join(".git"), &link).unwrap();
    app.git_folder_changed();
    assert!(app.git.repositories.is_empty());
    assert!(app.git.root.is_none());
    fs::remove_file(link).unwrap();
    app.open_authorized_folder(&dir).unwrap();
    assert_eq!(app.git.root.as_ref(), Some(&dir));
    assert_eq!(app.git.status.as_ref().unwrap().entries.len(), 2);
    let git = app.git.tool.get().unwrap();
    assert!(git.untrusted(&dir).is_some());
    let file = child.join("main.rs");
    let before = fs::read(&file).unwrap();
    app.confirm_commit_rollback(vec![file.clone()]);
    assert!(app.overlays.alert.is_some());
    assert_eq!(fs::read(file).unwrap(), before);
    let marker = dir.join(".git");
    let original = dir.join("old-metadata");
    fs::rename(&marker, &original).unwrap();
    std::os::unix::fs::symlink(&original, &marker).unwrap();
    app.git_rediscover();
    assert!(app.git.root.is_none());
    assert!(app.git.repositories.is_empty());
    let _ = fs::remove_dir_all(&dir);
}
