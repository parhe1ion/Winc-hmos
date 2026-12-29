//! 鸿蒙窗口恢复共享标签和窗格布局，撤销授权和退出检查整个窗口。

use std::fs;

use tempfile::{TempDir, tempdir};
use winc_editor::{
    Command,
    panes::{Axis, Node},
};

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
    assert_eq!(editor.documents.len(), 3);
    assert_eq!(editor.tab_count(), 1);
    let panes = editor.panes.tree.panes();
    assert_eq!(panes.len(), 2);
    assert_eq!(editor.panes.focused, panes[1]);
    let shared = editor.active().unwrap().id;
    assert_eq!(
        editor.active().unwrap().path.as_ref(),
        Some(&root.join("right.txt"))
    );
    let left = editor
        .documents
        .iter()
        .find(|doc| doc.path.as_ref() == Some(&root.join("left.txt")))
        .unwrap();
    let untitled = editor
        .documents
        .iter()
        .find(|doc| doc.path.is_none())
        .unwrap();
    assert_eq!(
        editor.pane_tabs(panes[0]),
        (vec![left.id, untitled.id, shared], Some(shared))
    );
    assert_eq!(editor.pane_tabs(panes[1]), (vec![shared], Some(shared)));
    assert!(left.is_dirty() && untitled.is_dirty());
    assert_eq!(left.text_range(0, 100).unwrap(), "修改左");
    assert_eq!(untitled.text_range(0, 100).unwrap(), "草稿");
    assert_eq!(fs::read_to_string(root.join("left.txt")).unwrap(), "左");
}

#[test]
fn nested_panes_keep_ratios_focus_and_each_active_tab() {
    let (private, mut session, grant) = split(true);
    let editor = session.desktop.editor_mut();
    let right = editor.panes.focused;
    let extra = editor.new_untitled();
    editor.documents[extra].execute(Command::Insert("右下".into()), 10, 4);
    editor.split(Axis::Column).unwrap();
    assert!(editor.focus_pane(right));
    editor.active = Some(0);
    editor.panes.expanded = true;
    let Node::Split { share, .. } = &mut editor.panes.tree else {
        panic!("应有左右两个窗格");
    };
    *share = 0.375;
    let tree = editor.panes.tree.clone();
    session.checkpoint(true).unwrap();
    drop(session);
    let mut restored = Session::new(private.path(), false).unwrap();
    restored.restore(vec![grant]).unwrap();
    let editor = restored.desktop.editor();
    assert_eq!(editor.panes.tree, tree);
    assert_eq!(editor.panes.focused, right);
    assert!(editor.panes.expanded);
    assert_eq!(editor.documents.len(), 4);
    let shared = editor.tabs()[0].id;
    let draft = &editor.tabs()[1];
    assert_eq!(draft.text_range(0, 100).unwrap(), "右下");
    assert_eq!(
        editor.pane_tabs(right),
        (vec![shared, draft.id], Some(shared))
    );
    let bottom = tree.panes()[2];
    assert_eq!(editor.pane_tabs(bottom), (vec![draft.id], Some(draft.id)));
    assert!(restored.desktop.draw(1024, 720, 1.).is_some());
}

#[test]
fn lost_authorization_removes_empty_panes_but_keeps_all_drafts() {
    let (private, mut session, _grant) = split(true);
    session.checkpoint(true).unwrap();
    drop(session);
    for _ in 0..2 {
        let mut restored = Session::new(private.path(), false).unwrap();
        restored.restore(Vec::new()).unwrap();
        let editor = restored.desktop.editor();
        assert!(!editor.panes.is_split());
        assert_eq!(editor.tab_count(), 2);
        assert!(
            editor
                .tabs()
                .iter()
                .all(|d| d.is_dirty() && d.path.is_none())
        );
        assert_eq!(editor.tabs()[0].text_range(0, 100).unwrap(), "修改左");
        assert_eq!(editor.tabs()[1].text_range(0, 100).unwrap(), "草稿");
        restored.checkpoint(true).unwrap();
    }
}

#[test]
fn missing_shared_file_keeps_each_remaining_tab_in_its_own_pane() {
    let (private, mut session, grant) = split(true);
    let editor = session.desktop.editor_mut();
    let draft = editor.new_untitled();
    editor.documents[draft].execute(Command::Insert("右侧".into()), 10, 4);
    editor.active = Some(0);
    session.checkpoint(true).unwrap();
    drop(session);
    fs::remove_file(grant.path.join("right.txt")).unwrap();
    let mut restored = Session::new(private.path(), false).unwrap();
    restored.restore(vec![grant]).unwrap();
    let editor = restored.desktop.editor_mut();
    let panes = editor.panes.tree.panes();
    assert_eq!(panes.len(), 2);
    assert_eq!(editor.panes.focused, panes[1]);
    assert_eq!(editor.tab_count(), 1);
    assert_eq!(editor.active().unwrap().text_range(0, 100).unwrap(), "右侧");
    assert!(editor.focus_pane(panes[0]));
    assert_eq!(editor.tab_count(), 2);
    assert_eq!(
        editor.active().unwrap().text_range(0, 100).unwrap(),
        "修改左"
    );
    assert_eq!(editor.tabs()[1].text_range(0, 100).unwrap(), "草稿");
}

#[test]
fn omitted_tab_and_interrupted_save_copy_stay_visible_across_restarts() {
    let (private, mut session, grant) = split(true);
    session.checkpoint(true).unwrap();
    drop(session);
    let file = private.path().join("session.json");
    let mut saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    // 布局漏记左侧的未命名标签，另有一份上次保存中断时写完的副本。
    let tabs = saved["panes"]["panes"][0]["tabs"].as_array_mut().unwrap();
    let omitted = tabs.remove(1).as_u64().unwrap() as usize;
    assert!(saved["tabs"][omitted]["path"].is_null());
    fs::write(file, serde_json::to_vec(&saved).unwrap()).unwrap();
    let dir = private.path().join("document-backups");
    fs::create_dir_all(&dir).unwrap();
    let copy = "恢复副本";
    fs::write(
        dir.join(format!(
            ".edited-file.txt.winc-0123456789abcdef.{}.ok",
            copy.len()
        )),
        copy,
    )
    .unwrap();
    for _ in 0..2 {
        let mut restored = Session::new(private.path(), false).unwrap();
        restored.restore(vec![grant.clone()]).unwrap();
        let editor = restored.desktop.editor_mut();
        let panes = editor.panes.tree.panes();
        assert_eq!(panes.len(), 2);
        assert_eq!(editor.documents.len(), 4);
        assert_eq!(editor.panes.focused, panes[1]);
        assert!(editor.documents.iter().all(|doc| editor.has_tab(doc.id)));
        assert!(editor.focus_pane(panes[0]));
        assert_eq!(editor.tab_count(), 4);
        for expected in ["草稿", "修改左", copy] {
            assert!(
                editor
                    .tabs()
                    .iter()
                    .any(|doc| { doc.is_dirty() && doc.text_range(0, 100).unwrap() == expected })
            );
        }
        assert!(editor.focus_pane(panes[1]));
        restored.checkpoint(true).unwrap();
    }
}

#[test]
fn missing_or_invalid_layout_keeps_the_flat_session_with_drafts() {
    let (private, mut session, grant) = split(true);
    session.checkpoint(true).unwrap();
    drop(session);
    let file = private.path().join("session.json");
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert!(saved["panes"]["tree"].is_object());
    for variant in 0..5 {
        let mut record = saved.clone();
        match variant {
            0 => {
                record.as_object_mut().unwrap().remove("panes");
            }
            1 => record["panes"]["tree"]["first"]["pane"] = u32::MAX.into(),
            2 => record["panes"]["tree"]["first"]["pane"] = 1.into(),
            3 => record["panes"]["panes"][0]["tabs"][0] = u64::MAX.into(),
            _ => record["panes"]["focused"] = 5.into(),
        }
        fs::write(&file, serde_json::to_vec(&record).unwrap()).unwrap();
        let mut restored = Session::new(private.path(), false).unwrap();
        restored.restore(vec![grant.clone()]).unwrap();
        let editor = restored.desktop.editor();
        assert!(!editor.panes.is_split());
        assert_eq!(editor.tab_count(), 3);
        assert_eq!(
            editor.active().unwrap().path.as_ref(),
            Some(&grant.path.join("right.txt"))
        );
        assert_eq!(editor.tabs().iter().filter(|doc| doc.is_dirty()).count(), 2);
    }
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
