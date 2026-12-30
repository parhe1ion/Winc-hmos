//! 语言服务器会话管理中独立函数的测试。用到符号链接，只在 Unix 上编译。

use super::receive::take_diagnostics;
use super::*;

/// 主目录是符号链接时同时给出链接写法和真实路径；不是链接时只有一种写法。
#[test]
fn home_spellings_include_the_real_path_of_a_linked_home() {
    let dir = std::env::temp_dir().join(format!("winc-lsp-home-spellings-{}", std::process::id()));
    let real = dir.join("real-home");
    let link = dir.join("home");
    std::fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let real = winc_config::files::canonicalize(&real).unwrap();
    assert_eq!(home_spellings(Some(link.clone())), [link, real.clone()]);
    assert_eq!(home_spellings(Some(real.clone())), [real]);
    assert!(home_spellings(None).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 回归 #1770：接收 `didChange` 但 `publishDiagnostics` 仍使用自身单调计数（如开启 `updateOnInsert`
/// 的 `bacon-ls`）的服务器，即使诊断版本与客户端文档版本不同也能正常采用；同一版本的后续更新仍采用，
/// 严格倒退的乱序版本被忽略。
#[test]
fn diagnostics_accept_server_monotonic_versions_and_reject_regressed_versions() {
    let mut editor = winc_editor::Editor::default();
    let index = editor.new_untitled();
    let id = editor.documents[index].id;
    let doc = editor.document_mut(id).unwrap();
    doc.path = Some(PathBuf::from("/tmp/main.rs"));
    doc.attach_lsp(
        1,
        winc_lsp::PositionEncoding::Utf16,
        winc_lsp::SyncKind::Full,
    )
    .unwrap();
    let revision = doc.revision;

    let uri = "file:///tmp/main.rs".to_owned();
    let mut session = Session::default();
    session.documents.insert(
        id,
        Sent {
            uri: uri.clone(),
            server: 1,
            version: 5,
            synced: true,
            revision,
            diagnostic_version: None,
            inactive_version: None,
            counts: (0, 0),
            pulled: (0, 0),
        },
    );
    for (version, expected) in [
        (Some(1), (Some(id), true)),
        (Some(2), (Some(id), true)),
        (Some(2), (Some(id), true)),
        (Some(1), (None, false)),
        (None, (Some(id), true)),
    ] {
        let diag = Diagnostics {
            uri: uri.clone(),
            version,
            items: Vec::new(),
        };
        assert_eq!(take_diagnostics(&mut session, &mut editor, &diag), expected);
    }
}

#[cfg(feature = "embedded")]
#[test]
fn local_server_targets_follow_the_current_project_and_do_not_follow_links() {
    use std::fs;
    use winc_config::Config;
    use winc_editor::Editor;
    let temp = tempfile::tempdir().unwrap();
    let parent = fs::canonicalize(temp.path()).unwrap();
    let root = parent.join("project");
    fs::create_dir(&root).unwrap();
    let file = root.join("源.lua");
    let outside = parent.join("outside.lua");
    let link = root.join("linked.lua");
    fs::write(&file, "return 1").unwrap();
    fs::write(&outside, "return 2").unwrap();
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    let mut app = App::for_test(Editor::for_authorized_files(), Config::default());
    app.host = Some(Default::default());
    let uri = |path: &Path| winc_lsp::file_uri(path).unwrap();
    assert!(app.lsp_target_path(&root, &uri(&file)).is_none());
    app.editor.open(&file);
    let doc = app.editor.active().unwrap();
    assert!(doc.supports_lsp());
    assert!(!app.lsp_document_available(doc));
    app.editor.open_authorized_folder(&root, false).unwrap();
    assert!(app.lsp_document_available(app.editor.active().unwrap()));
    assert_eq!(
        app.lsp_target_path(&root, &uri(&file)).as_ref(),
        Some(&file)
    );
    assert!(app.lsp_target_path(&root, &uri(&outside)).is_none());
    assert!(app.lsp_target_path(&root, &uri(&link)).is_none());
    let queued = app.tree_path_check();
    assert!(queued(&file).is_ok());
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(&outside, &file).unwrap();
    assert!(queued(&file).is_err());
    app.editor.workspace = None;
    assert!(queued(&root).is_err());
}

#[cfg(feature = "embedded")]
#[test]
fn forgetting_local_grants_preserves_only_remote_server_approvals() {
    let mut app = App::for_test(
        winc_editor::Editor::for_authorized_files(),
        Default::default(),
    );
    app.host = Some(Default::default());
    let remote = winc_backend::virtual_path(
        &winc_backend::Target::new("user@host").unwrap(),
        b"/project",
    );
    let approval = |root: &Path| {
        winc_config::Json::Array(vec![
            prompt::path_identity(root),
            prompt::path_identity(Path::new("/bin/server")),
        ])
        .compact()
    };
    let local = approval(Path::new("/projects/test"));
    let other = approval(&remote);
    app.state.lsp.approved = vec![local, other.clone()];
    app.forget_local_lsp_approvals();
    assert_eq!(app.state.lsp.approved, [other]);
    assert_eq!(
        app.link.shared.lsp_policy(&app.state).borrow().approved,
        app.state.lsp.approved
    );
}
