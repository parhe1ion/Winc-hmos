//! 在宿主的事件队列中启动真实子进程，覆盖授权切换与后台结果投递。

use super::*;
use crate::app::embedded::Embedded;

fn pump_until(window: &mut Embedded, done: impl Fn(&Editor) -> bool) {
    let until = Instant::now() + TIMEOUT;
    loop {
        if window.pump() {
            window.draw(960, 640, 1.0).unwrap();
        }
        if done(window.editor()) {
            return;
        }
        assert!(Instant::now() < until, "等待嵌入窗口的语言服务器超时");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_file_alone_does_not_authorize_a_server_and_revocation_closes_it_with_a_draft_open() {
    let root = sample_folder("embedded-language-server");
    let path = root.join("short.rs");
    let script = root.join("fake-ls");
    let trace = root.join("messages.jsonl");
    winc_backend::testing::write_script(&script, SERVER);
    let uri = winc_lsp::file_uri(&path).unwrap();
    let command = format!(r#""{}" "{uri}" "{}" ok"#, script.display(), trace.display());
    let mut config = Config {
        lsp_auto_start: Some(true),
        git_enabled: Some(false),
        ..Default::default()
    };
    config
        .lsp_commands
        .insert("rust".into(), vec![command.into()]);
    let mut host = Embedded::new(config, None, FontSet::default()).unwrap();
    host.authorize(&path, false);
    host.editor_mut().open(&path);
    host.draw(960, 640, 1.0).unwrap();
    assert!(!host.editor().active().unwrap().lsp_attached());
    host.authorize(&root, true);
    host.folder(&root).unwrap();
    pump_until(&mut host, |editor| {
        editor
            .active()
            .is_some_and(|doc| doc.lsp_diagnostics(0..2).count() == 2)
    });
    assert!(opened_on(&trace, &root, &path));
    assert_eq!(starts(&trace), 1);
    host.detach();
    host.draw(984, 640, 1.0).unwrap();
    assert!(host.editor().active().unwrap().lsp_attached());
    let index = host.editor_mut().new_untitled();
    host.editor_mut().documents[index].execute(
        winc_editor::Command::Insert("保留草稿".into()),
        20,
        4,
    );
    assert!(host.editor().documents[index].is_dirty());
    assert!(host.forget());
    pump_until(&mut host, |_| {
        methods(&trace).iter().any(|method| method == "exit")
    });
    assert!(methods(&trace).iter().any(|method| method == "shutdown"));
    assert_eq!(host.editor().documents.len(), 1);
    let draft = host.editor().active().unwrap();
    assert_eq!(
        draft.text_range(0, draft.text().end_pos()).unwrap(),
        "保留草稿"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn initialization_timeout_releases_the_server_and_allows_retry_with_unsaved_edits() {
    let dir = sample_folder("embedded-language-timeout")
        .canonicalize()
        .unwrap();
    let path = dir.join("short.rs");
    let script = dir.join("fake-ls");
    let trace = dir.join("messages.jsonl");
    winc_backend::testing::write_script(&script, SERVER);
    let uri = winc_lsp::file_uri(&path).unwrap();
    let command = |mode| {
        format!(
            r#""{}" "{uri}" "{}" {mode}"#,
            script.display(),
            trace.display()
        )
    };
    let mut app = open_project(&dir);
    app.config.lsp_initialize_timeout = Some(1);
    app.settings_commit_lsp("rust", 0, Some(command("stall")));
    wait_for(&mut app, |app| {
        !app.lsp_running() && app.lsp_hub().borrow().failed_programs().contains(&script)
    });
    assert_eq!(methods(&trace), ["initialize"]);
    let doc = app.editor.active_mut().unwrap();
    assert!(!doc.lsp_attached());
    doc.execute(winc_editor::Command::Insert("// draft\n".into()), 20, 4);
    app.settings_commit_lsp("rust", 0, Some(command("ok")));
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
    });
    assert_eq!(starts(&trace), 2);
    assert!(interactive::text(&app).starts_with("// draft\n"));
    assert!(app.editor.active().unwrap().is_dirty());
    finish_server_fixture(app, dir);
}

#[test]
fn editing_commands_in_the_embedded_window_replaces_the_server_of_the_active_document() {
    let dir = sample_folder("embedded-language-commands")
        .canonicalize()
        .unwrap();
    let path = dir.join("short.rs");
    let script = dir.join("fake-ls");
    winc_backend::testing::write_script(&script, SERVER);
    let uri = winc_lsp::file_uri(&path).unwrap();
    let mut app = open_project(&dir);
    for name in ["first", "second"] {
        let trace = dir.join(name);
        let command = format!(r#""{}" "{uri}" "{}" ok"#, script.display(), trace.display());
        app.settings_commit_lsp("rust", 0, Some(command));
        wait_for(&mut app, |app| {
            opened_on(&trace, &dir, &path)
                && app.editor.active().unwrap().lsp_diagnostics(0..2).count() == 2
        });
    }
    app.settings_commit_lsp("rust", 0, None);
    wait_for(&mut app, |app| !app.lsp_running());
    for name in ["first", "second"] {
        let trace = dir.join(name);
        assert_eq!(starts(&trace), 1);
        assert!(methods(&trace).iter().any(|m| m == "shutdown"));
    }
    assert!(!app.editor.active().unwrap().lsp_attached());
    finish_server_fixture(app, dir);
}

fn open_project(dir: &std::path::Path) -> App {
    let mut app = blank_app(false);
    app.host = Some(Default::default());
    app.editor = Editor::for_authorized_files();
    app.config.lsp_auto_start = Some(true);
    app.config.lsp_enabled = Some(true);
    app.host.as_mut().unwrap().authorize(dir, true);
    app.open_authorized_folder(dir).unwrap();
    app.open_path(&dir.join("short.rs"));
    app.track_lsp();
    app
}

#[test]
fn workspace_edits_reject_linked_targets_without_changing_the_open_document() {
    use std::fs;
    let dir = sample_folder("embedded-language-edits");
    let path = dir.join("short.rs");
    let script = dir.join("fake-ls");
    let trace = dir.join("messages.jsonl");
    winc_backend::testing::write_script(&script, SERVER);
    let uri = winc_lsp::file_uri(&path).unwrap();
    let other = dir.join("a.txt");
    let original = fs::read_to_string(&other).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("unrelated.txt");
    fs::write(&target, &original).unwrap();
    fs::remove_file(&other).unwrap();
    std::os::unix::fs::symlink(&target, &other).unwrap();
    let mut app = open_project(&dir);
    let command = format!(
        r#""{}" "{uri}" "{}" pair"#,
        script.display(),
        trace.display()
    );
    app.settings_commit_lsp("rust", 0, Some(command));
    wait_for(&mut app, |app| app.editor.active().unwrap().lsp_attached());
    for allowed in [false, true] {
        if allowed {
            fs::remove_file(&other).unwrap();
            fs::write(&other, &original).unwrap();
        }
        app.jump_to(0, 7, 0);
        interactive::show_actions(&mut app);
        app.run_menu_command(MenuCommand::LspApplyAction(0));
        let answer = format!(r#""id":"apply-1","result":{{"applied":{allowed}"#);
        wait_for(&mut app, |_| {
            fs::read_to_string(&trace)
                .unwrap_or_default()
                .contains(&answer)
        });
        assert_eq!(fs::read_to_string(&target).unwrap(), original);
        assert_eq!(app.editor.documents.len(), if allowed { 2 } else { 1 });
        assert_eq!(app.editor.active().unwrap().is_dirty(), allowed);
    }
    assert!(interactive::text(&app).starts_with("fn fixed("));
    finish_server_fixture(app, dir);
}
