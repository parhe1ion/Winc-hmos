//! 鸿蒙窗口平铺恢复各窗格的文档，撤销授权和退出检查整个窗口。

use std::fs;

use tempfile::{TempDir, tempdir};
use winc_editor::{Command, panes::Axis};

use crate::ohos::{Event, Grant, Session};

/// 左侧有已修改的文件，右侧只显示两个窗格共用的已保存文件。
fn split(draft: bool) -> (TempDir, Session, Grant) {
    let private = tempdir().unwrap();
    let root = winc_config::files::canonicalize(private.path())
        .unwrap()
        .join("项目");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("left.txt"), "左").unwrap();
    fs::write(root.join("right.txt"), "右").unwrap();
    let grant = Grant {
        uri: format!("file://docs{}", root.display()),
        path: root.clone(),
        persistent: true,
    };
    let mut session = Session::new(private.path(), false).unwrap();
    session.restore(Vec::new()).unwrap();
    session.desktop.authorize(&root, true);
    session.disk.register(grant.clone(), true);
    session.desktop.folder(&root).unwrap();
    let editor = session.desktop.editor_mut();
    let left = editor.open(&root.join("left.txt"));
    editor.documents[left].execute(Command::Insert("修改".into()), 10, 4);
    if draft {
        let index = editor.new_untitled();
        editor.documents[index].execute(Command::Insert("草稿".into()), 10, 4);
    }
    editor.open(&root.join("right.txt"));
    session.checkpoint(true).unwrap();
    session.desktop.editor_mut().split(Axis::Row).unwrap();
    assert_eq!(session.desktop.editor().tab_count(), 1);
    assert!(!session.desktop.editor().active().unwrap().is_dirty());
    (private, session, grant)
}

#[test]
fn checkpoint_keeps_other_panes_edits_and_restores_shared_tabs_once() {
    let (private, mut session, grant) = split(true);
    let root = grant.path.clone();
    session.dispatch(Event::Checkpoint { wait: true });
    assert!(session.state().error.is_empty());
    drop(session);
    let mut restored = Session::new(private.path(), false).unwrap();
    restored.restore(vec![grant]).unwrap();
    let editor = restored.desktop.editor();
    assert_eq!(editor.tab_count(), 3);
    assert_eq!(
        editor.active().unwrap().path.as_ref(),
        Some(&root.join("right.txt"))
    );
    let left = editor
        .tabs()
        .iter()
        .find(|doc| doc.path.as_ref() == Some(&root.join("left.txt")))
        .unwrap();
    let untitled = editor.tabs().iter().find(|doc| doc.path.is_none()).unwrap();
    assert!(left.is_dirty() && untitled.is_dirty());
    assert_eq!(left.text_range(0, 100).unwrap(), "修改左");
    assert_eq!(untitled.text_range(0, 100).unwrap(), "草稿");
    assert_eq!(fs::read_to_string(root.join("left.txt")).unwrap(), "左");
}

#[test]
fn forget_checks_the_other_pane_then_closes_all_files_but_keeps_untitled() {
    let (_private, mut session, grant) = split(true);
    session.dispatch(Event::Forget);
    let state = session.state();
    assert!(!state.error.is_empty() && state.revoke.is_empty());
    assert_eq!(session.desktop.editor().root(), Some(grant.path.as_path()));
    let editor = session.desktop.editor_mut();
    let left = editor
        .documents
        .iter_mut()
        .find(|doc| doc.path.as_ref() == Some(&grant.path.join("left.txt")))
        .unwrap();
    left.execute(Command::Undo, 10, 4);
    assert!(!left.is_dirty());
    session.dispatch(Event::Forget);
    let state = session.state();
    assert!(state.error.is_empty(), "{}", state.error);
    assert_eq!(state.revoke, [grant.uri]);
    let editor = session.desktop.editor();
    assert!(editor.root().is_none());
    assert_eq!(editor.documents.len(), 1);
    let remaining = &editor.documents[0];
    assert!(remaining.path.is_none() && remaining.is_dirty());
    assert_eq!(remaining.text_range(0, 100).unwrap(), "草稿");
}

#[test]
fn quit_requires_confirmation_for_a_dirty_file_in_another_pane() {
    let (_private, mut session, _grant) = split(false);
    session.dispatch(Event::Quit);
    assert!(!session.state().quit);
    assert!(
        session
            .desktop
            .editor()
            .documents
            .iter()
            .any(|d| d.is_dirty())
    );
}
