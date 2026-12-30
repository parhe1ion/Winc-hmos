//! 从鸿蒙窗口的按键、选择器和恢复事件验证桌面编辑器的授权和文件读写。

use crate::ohos::*;
use serde_json::Value;
use std::fs;
use std::time::{Duration, Instant};
use tempfile::{TempDir, tempdir};
use winc_config::files::canonicalize;
use winc_core::{Lines, Selection};
use winc_editor::{Command, Document, Encoding};
use winc_keymap::Action;

fn sandbox() -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let path = canonicalize(dir.path()).unwrap();
    (dir, path)
}

fn grant(path: &Path) -> Grant {
    let escaped = path
        .to_string_lossy()
        .replace(' ', "%20")
        .replace('#', "%23");
    Grant {
        uri: format!("file://docs{escaped}"),
        path: path.to_owned(),
        persistent: true,
    }
}

fn boot(private: &Path) -> (Session, State) {
    fs::create_dir_all(private).unwrap();
    let mut s = Session::new(private, false).unwrap();
    let state = s.state();
    assert!(state.restore);
    (s, state)
}

#[track_caller]
fn send(s: &mut Session, event: Event) -> State {
    s.dispatch(event);
    let state = s.state();
    assert!(state.error.is_empty(), "{}", state.error);
    state
}

#[track_caller]
fn rejected(s: &mut Session, event: Event) {
    s.dispatch(event);
    assert!(!s.state().error.is_empty());
}

fn fresh(private: &Path) -> Session {
    let (mut s, state) = boot(private);
    assert!(state.uris.is_empty());
    send(&mut s, Event::Restore { grants: vec![] });
    s
}

fn shutdown(mut s: Session) {
    send(&mut s, Event::Checkpoint { wait: true });
}

fn wait(s: &mut Session) {
    let start = Instant::now();
    while s.desktop.busy() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "等待后台读写超时"
        );
        std::thread::sleep(Duration::from_millis(2));
        send(s, Event::Poll);
    }
}

fn active(s: &Session) -> &Document {
    s.desktop.editor().active().unwrap()
}

fn content(s: &Session) -> String {
    let text = active(s).text();
    text.substring(0, text.end_pos())
}

fn input(s: &mut Session, text: &str) {
    send(s, Event::Input { text: text.into() });
}

fn shortcut(s: &mut Session, key: &str, shift: bool) -> State {
    s.press(key, true, shift);
    send(s, Event::Poll)
}

fn new(s: &mut Session) -> DocumentId {
    super::new_file(s);
    send(s, Event::Poll);
    assert!(active(s).path.is_none());
    active(s).id
}

fn next_tab(s: &mut Session) {
    if cfg!(target_os = "macos") {
        shortcut(s, "]", true);
    } else {
        s.desktop.key("right", false, false, true, true);
        s.desktop.key("right", false, false, false, false);
        send(s, Event::Poll);
    }
    wait(s);
}

// 默认 IDEA 方案通过命令面板打开选择器，按界面上的命令名称搜索。
fn palette(s: &mut Session, action: Action) -> State {
    shortcut(s, "a", true);
    input(s, action.title());
    s.press("enter", false, false);
    send(s, Event::Poll)
}

fn open_grant(s: &mut Session, grant: Grant) {
    let panel = palette(s, Action::OpenFile)
        .panel
        .expect("打开文件命令未请求选择器");
    assert_eq!(panel.kind, "file");
    send(s, Event::Picked { grant: Some(grant) });
    wait(s);
}

fn open(s: &mut Session, file: &Path) -> DocumentId {
    open_grant(s, grant(file));
    assert_eq!(active(s).path.as_deref(), Some(file));
    active(s).id
}

fn folder(s: &mut Session, root: &Path) {
    assert_eq!(palette(s, Action::OpenFolder).panel.unwrap().kind, "folder");
    send(
        s,
        Event::Picked {
            grant: Some(grant(root)),
        },
    );
    assert_eq!(s.desktop.editor().root(), Some(root));
}

fn quick_open(s: &mut Session, file: &Path) -> DocumentId {
    shortcut(s, if cfg!(target_os = "macos") { "o" } else { "n" }, true);
    choose_file(s, file)
}

fn choose_file(s: &mut Session, file: &Path) -> DocumentId {
    shortcut(s, "a", false);
    let query = file.file_name().unwrap().to_str().unwrap();
    input(s, query);
    let start = Instant::now();
    // 文件索引在后台建立，查询尚无结果时按回车不会关闭快速打开。
    loop {
        assert_eq!(s.desktop.ime_context().text, query);
        s.press("enter", false, false);
        send(s, Event::Poll);
        if s.desktop
            .editor()
            .active()
            .is_some_and(|doc| doc.path.as_deref() == Some(file))
        {
            wait(s);
            return active(s).id;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "快速打开超时 {}",
            file.display()
        );
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn save(s: &mut Session) {
    assert!(shortcut(s, "s", false).panel.is_none());
    wait(s);
}

fn save_as(s: &mut Session, file: &Path) {
    let panel = palette(s, Action::SaveAs)
        .panel
        .expect("另存为命令未请求选择器");
    assert_eq!(panel.kind, "save");
    send(
        s,
        Event::Picked {
            grant: Some(grant(file)),
        },
    );
    wait(s);
}

#[test]
fn folder_and_file_picker_resolve_the_same_chinese_path() {
    let (_dir, base) = sandbox();
    let root = base.join("我的项目 #1");
    let path = root.join("源码/示例 #3.rs");
    let other = base.join("其他.txt");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "// 第一行\n// 中文🙂\n").unwrap();
    fs::write(&other, "独立文档").unwrap();
    let mut s = fresh(&base.join("private"));
    folder(&mut s, &root);
    let picked = quick_open(&mut s, &path);
    assert_eq!(s.disk.grants.len(), 1);
    assert!(!s.disk.permits(&other));
    assert_eq!(content(&s), "// 第一行\n// 中文🙂\n");
    let count = s.desktop.editor().tabs().len();
    assert_eq!(open(&mut s, &path), picked);
    assert_eq!(s.desktop.editor().tabs().len(), count);
    assert_eq!(s.disk.grants.len(), 2);
    assert_eq!(
        palette(&mut s, Action::OpenFile).panel.unwrap().kind,
        "file"
    );
    send(&mut s, Event::Picked { grant: None });
    assert_eq!(active(&s).id, picked);
    rejected(
        &mut s,
        Event::Picked {
            grant: Some(grant(&other)),
        },
    );
    assert!(!s.disk.permits(&other));
    open(&mut s, &other);
    assert_eq!(content(&s), "独立文档");
}

#[test]
fn saved_bytes_match_desktop_for_utf8_bom_gbk_and_crlf() {
    for (codec, ending) in [("UTF-8", "\n"), ("UTF-8 BOM", "\r\n"), ("GBK", "\r\n")] {
        let (_dir, base) = sandbox();
        let path = base.join("鸿蒙.txt");
        let reference = base.join("桌面.txt");
        let encoding = Encoding::from_key(codec).unwrap();
        let original = format!("你好，世界。这是一段用 {codec} 写的中文。{ending}");
        let bytes = encoding.encode(&original).unwrap();
        fs::write(&path, &bytes).unwrap();
        fs::write(&reference, &bytes).unwrap();
        let mut desktop = Document::open(DocumentId(100), reference.clone()).unwrap();
        let mut s = fresh(&base.join("private"));
        open(&mut s, &path);
        assert_eq!(active(&s).encoding, desktop.encoding);
        assert_eq!(active(&s).line_ending, desktop.line_ending);
        assert_eq!(content(&s), original);
        input(&mut s, "改：");
        s.press("enter", false, false);
        for command in [Command::Paste("改：".into()), Command::Newline] {
            desktop.execute(command, 24, s.desktop.editor().active_tab_width());
        }
        desktop.save().unwrap();
        save(&mut s);
        assert!(!active(&s).is_dirty());
        let actual = fs::read(&path).unwrap();
        assert_eq!(actual, fs::read(reference).unwrap(), "{codec}");
        let expected = format!("改：{ending}{original}");
        assert_eq!(actual, encoding.encode(&expected).unwrap(), "{codec}");
        let mut reopened = fresh(&base.join("reopened"));
        open(&mut reopened, &path);
        assert_eq!(content(&reopened), expected);
    }
}

#[test]
fn edits_and_tab_switches_while_saving_keep_the_new_revision_dirty() {
    let (_dir, base) = sandbox();
    let path = base.join("后台写入.txt");
    fs::write(&path, "正文").unwrap();
    let mut s = fresh(&base.join("private"));
    let id = open(&mut s, &path);
    input(&mut s, "第一版");
    // 尚未向桌面事件循环收取保存结果时，继续输入并切换标签。
    s.press("s", true, false);
    assert!(s.desktop.busy());
    s.desktop.commit("追加".into());
    super::new_file(&mut s);
    let other = active(&s).id;
    assert_ne!(other, id);
    wait(&mut s);
    assert_eq!(active(&s).id, other);
    assert!(s.desktop.editor().document(id).unwrap().is_dirty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "第一版正文");
    next_tab(&mut s);
    assert_eq!(active(&s).id, id);
    assert_eq!(content(&s), "第一版追加正文");
    shortcut(&mut s, "z", false);
    assert_eq!(content(&s), "第一版正文");
    assert!(!active(&s).is_dirty());
    shortcut(&mut s, "z", true);
    save(&mut s);
    assert_eq!(fs::read_to_string(&path).unwrap(), "第一版追加正文");
}

#[test]
fn external_rewrite_or_deletion_requires_a_separate_destination() {
    for deleted in [false, true] {
        let (_dir, base) = sandbox();
        let original = base.join("原文.txt");
        let copy = base.join("副本 #1.txt");
        fs::write(&original, "正文").unwrap();
        let mut s = fresh(&base.join("private"));
        open(&mut s, &original);
        input(&mut s, "我的");
        if deleted {
            fs::remove_file(&original).unwrap();
        } else {
            fs::write(&original, "另一个程序的新内容").unwrap();
        }
        save(&mut s);
        assert!(active(&s).is_dirty());
        // 保留磁盘上的外部版本，取消覆盖后再从另存为选择目标。
        s.press("escape", false, false);
        send(&mut s, Event::Poll);
        save_as(&mut s, &original);
        assert!(active(&s).is_dirty());
        assert_eq!(content(&s), "我的正文");
        s.press("escape", false, false);
        send(&mut s, Event::Poll);
        save_as(&mut s, &copy);
        assert_eq!(active(&s).path.as_ref(), Some(&copy));
        assert!(!active(&s).is_dirty());
        assert_eq!(fs::read_to_string(&copy).unwrap(), "我的正文");
        if deleted {
            assert!(!original.exists());
        } else {
            assert_eq!(fs::read_to_string(original).unwrap(), "另一个程序的新内容");
        }
    }
}

#[test]
fn read_only_targets_never_replace_the_original_or_clear_dirty_text() {
    let (_dir, base) = sandbox();
    let path = base.join("文档.txt");
    let target = base.join("另存为.txt");
    fs::write(&path, "正文").unwrap();
    fs::write(&target, "已有内容").unwrap();
    let mut s = fresh(&base.join("private"));
    open(&mut s, &path);
    input(&mut s, "编辑");
    for file in [&path, &target] {
        let old = fs::metadata(file).unwrap().permissions();
        let mut readonly = old.clone();
        readonly.set_readonly(true);
        fs::set_permissions(file, readonly).unwrap();
        if file == &target {
            save_as(&mut s, file);
        } else {
            save(&mut s);
        }
        fs::set_permissions(file, old).unwrap();
        assert_eq!(active(&s).path.as_ref(), Some(&path));
        assert!(active(&s).is_dirty());
        assert_eq!(content(&s), "编辑正文");
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), "正文");
    assert_eq!(fs::read_to_string(&target).unwrap(), "已有内容");
    // 系统选择器可在另存位置预先创建空文件。
    fs::write(&target, []).unwrap();
    save_as(&mut s, &target);
    assert_eq!(fs::read_to_string(target).unwrap(), "编辑正文");
    assert_eq!(fs::read_to_string(path).unwrap(), "正文");
}

fn positions(s: &Session) -> Vec<(Option<PathBuf>, Selection, f64, f32, bool)> {
    s.desktop
        .editor()
        .tabs()
        .iter()
        .map(|doc| {
            (
                doc.path.clone(),
                doc.selection,
                doc.scroll_line,
                doc.scroll_x,
                doc.is_dirty(),
            )
        })
        .collect()
}

#[test]
fn tab_switch_preserves_selections_and_restart_uses_desktop_places_and_draft_selection() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let root = base.join("项目 #1");
    fs::create_dir(&root).unwrap();
    let mut s = fresh(&private);
    let original = format!("中文🙂{}\n", "abcd".repeat(50)).repeat(100);
    let paths = (0..3)
        .map(|i| root.join(format!("文件 {i}.txt")))
        .collect::<Vec<_>>();
    for path in &paths {
        fs::write(path, &original).unwrap();
    }
    folder(&mut s, &root);
    for (i, path) in paths.iter().enumerate() {
        quick_open(&mut s, path);
        if i == 1 {
            input(&mut s, "草稿");
        }
        send(
            &mut s,
            Event::Select {
                start: 12 + i,
                end: 5 + i,
            },
        );
        // 直接设定水平和垂直滚动位置，避免让字体与窗口尺寸决定待恢复的值。
        let doc = s.desktop.editor_mut().active_mut().unwrap();
        doc.scroll_line = i as f64 + 4.5;
        doc.scroll_x = i as f32 + 3.5;
    }
    next_tab(&mut s);
    next_tab(&mut s);
    assert_eq!(active(&s).path.as_ref(), Some(&paths[1]));
    let mut expected = positions(&s);
    assert_eq!(expected.len(), 3);
    assert!(
        expected
            .iter()
            .all(|(_, sel, y, x, _)| sel.anchor > sel.head && *y > 0. && *x > 0.)
    );
    assert!(expected[1].4);
    for _ in 0..3 {
        next_tab(&mut s);
    }
    assert_eq!(positions(&s), expected);
    // 重新启动时，已保存文件按行列与视口首行恢复。草稿从备份取回完整选区。
    for (_, selection, top, x, draft) in &mut expected {
        *x = 0.0;
        if *draft {
            *top = 0.0;
        } else {
            *selection = Selection::point(selection.head);
            *top = top.floor();
        }
    }
    shutdown(s);

    for round in 0..2 {
        let (mut restored, start) = boot(&private);
        assert_eq!(start.uris, [grant(&root).uri]);
        send(
            &mut restored,
            Event::Restore {
                grants: vec![grant(&root)],
            },
        );
        assert_eq!(active(&restored).path.as_ref(), Some(&paths[1]));
        assert_eq!(restored.desktop.editor().root(), Some(root.as_path()));
        assert_eq!(content(&restored), format!("草稿{original}"));
        if round == 0 {
            // 桌面按需加载后台标签。未逐一打开前就进入后台也要保留旧位置。
            send(&mut restored, Event::Checkpoint { wait: true });
        }
        for _ in 0..3 {
            next_tab(&mut restored);
        }
        assert_eq!(positions(&restored), expected);
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), original);
        rejected(&mut restored, Event::Forget);
        assert_eq!(positions(&restored), expected);
        shortcut(&mut restored, "z", false);
        assert_eq!(content(&restored), original);
    }
}

#[test]
fn restart_uses_line_and_column_after_an_external_edit_and_restores_project_settings() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let root = base.join("项目");
    fs::create_dir(&root).unwrap();
    let file = root.join("text.txt");
    fs::write(&file, "a\n123456\nend").unwrap();
    let mut s = fresh(&private);
    folder(&mut s, &root);
    quick_open(&mut s, &file);
    let editor = s.desktop.editor_mut();
    editor.pin_tab(0, true);
    let doc = editor.active_mut().unwrap();
    doc.set_primary(Selection::new(3, 6));
    doc.toggle_bookmark();
    doc.set_locked(true);
    doc.choose_language(winc_syntax::detect("file.rs"));
    let codec = Encoding::from_key("GBK").unwrap();
    doc.restore_chosen_encoding(codec);
    shutdown(s);

    let changed = "改过的首行\n123456\nend";
    fs::write(&file, codec.encode(changed).unwrap()).unwrap();
    let (mut s, _) = boot(&private);
    send(
        &mut s,
        Event::Restore {
            grants: vec![grant(&root)],
        },
    );
    wait(&mut s);
    assert_eq!(content(&s), changed);
    let doc = active(&s);
    assert_eq!(
        doc.selection,
        Selection::point(doc.text().line_start(1) + 4)
    );
    assert_eq!(doc.bookmark_lines(), [1]);
    assert!(doc.is_locked() && doc.is_pinned());
    assert_eq!(doc.chosen_encoding(), Some(codec));
    assert_eq!(
        doc.chosen_language().unwrap().id,
        winc_syntax::detect("file.rs").id
    );
}

#[test]
fn missing_or_mismatched_authorization_only_restores_the_draft_as_untitled() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let root = base.join("项目");
    fs::create_dir(&root).unwrap();
    let file = root.join("草稿.txt");
    fs::write(&file, "正文").unwrap();
    fs::write(root.join("已保存.txt"), "已保存").unwrap();
    let mut s = fresh(&private);
    folder(&mut s, &root);
    quick_open(&mut s, &root.join("已保存.txt"));
    quick_open(&mut s, &file);
    input(&mut s, "修改");
    shutdown(s);
    let authorized = grant(&root);
    let other = grant(&base);
    for grants in [
        vec![],
        vec![Grant {
            path: other.path,
            ..authorized.clone()
        }],
        vec![Grant {
            uri: other.uri,
            ..authorized.clone()
        }],
        vec![Grant {
            persistent: false,
            ..authorized.clone()
        }],
    ] {
        let (mut restored, state) = boot(&private);
        assert_eq!(state.uris, std::slice::from_ref(&authorized.uri));
        rejected(&mut restored, Event::Restore { grants });
        assert!(restored.disk.grants.is_empty());
        assert!(restored.desktop.editor().root().is_none());
        assert_eq!(restored.desktop.editor().tabs().len(), 1);
        assert!(active(&restored).path.is_none() && active(&restored).is_dirty());
        assert_eq!(content(&restored), "修改正文");
        assert_eq!(
            shortcut(&mut restored, "s", false).panel.unwrap().kind,
            "save"
        );
        send(&mut restored, Event::Picked { grant: None });
        assert_eq!(fs::read_to_string(&file).unwrap(), "正文");
    }
}

#[test]
fn forget_clears_grants_and_preserves_only_the_latest_committed_draft() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let root = base.join("项目");
    let file = base.join("项目外.txt");
    fs::create_dir(&root).unwrap();
    fs::write(&file, "独立文件").unwrap();
    let mut s = fresh(&private);
    folder(&mut s, &root);
    open(&mut s, &file);
    new(&mut s);
    input(&mut s, "第一版");
    send(&mut s, Event::Checkpoint { wait: false });
    input(&mut s, "已确认");
    send(
        &mut s,
        Event::Preview {
            text: "pinyin".into(),
            start: -1,
            end: -1,
        },
    );
    assert_eq!(s.desktop.preedit(), "pinyin");
    shutdown(s);
    let (mut restored, start) = boot(&private);
    let grants = vec![grant(&root), grant(&file)];
    assert_eq!(start.uris, [grants[0].uri.clone(), grants[1].uri.clone()]);
    send(&mut restored, Event::Restore { grants });
    assert_eq!(content(&restored), "第一版已确认");
    let state = send(&mut restored, Event::Forget);
    assert!(state.uris.is_empty());
    assert_eq!(state.revoke, start.uris);
    assert!(restored.disk.grants.is_empty());
    assert!(restored.desktop.editor().root().is_none());
    assert_eq!(restored.desktop.editor().tabs().len(), 1);
    assert!(active(&restored).is_dirty());
    drop(restored);
    let reopened = fresh(&private);
    assert!(reopened.disk.grants.is_empty());
    assert_eq!(reopened.desktop.editor().tabs().len(), 1);
    assert_eq!(content(&reopened), "第一版已确认");
}

#[test]
fn disabled_restore_skips_activation_but_preserves_drafts_and_the_ability_to_revoke() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let root = base.join("项目");
    fs::create_dir(&root).unwrap();
    let file = root.join("草稿.txt");
    fs::write(&file, "正文").unwrap();
    let mut s = fresh(&private);
    folder(&mut s, &root);
    open(&mut s, &file);
    input(&mut s, "修改");
    shutdown(s);
    fs::write(
        private.join("config.json"),
        r#"{"editor":{"restoreFolder":false}}"#,
    )
    .unwrap();
    let mut s = fresh(&private);
    assert!(s.desktop.editor().root().is_none());
    assert!(!s.disk.permits(&file));
    assert!(active(&s).path.is_none() && active(&s).is_dirty());
    assert_eq!(content(&s), "修改正文");
    assert_eq!(shortcut(&mut s, "s", false).panel.unwrap().kind, "save");
    send(&mut s, Event::Picked { grant: None });
    shutdown(s);
    let mut s = fresh(&private);
    assert_eq!(content(&s), "修改正文");
    assert_eq!(
        send(&mut s, Event::Forget).revoke,
        [grant(&root).uri, grant(&file).uri]
    );
    assert_eq!(fs::read_to_string(file).unwrap(), "正文");
}

#[test]
fn empty_launch_uses_the_configured_desktop_startup_view() {
    let (_dir, base) = sandbox();
    fs::write(
        base.join("config.json"),
        r#"{"editor":{"startupView":"newFile"}}"#,
    )
    .unwrap();
    let s = fresh(&base);
    assert!(active(&s).path.is_none() && !active(&s).is_dirty());
    assert_eq!(s.desktop.editor().tab_count(), 1);
}

#[test]
fn partial_revocation_retries_only_failed_uris_without_reactivating_them() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let a = base.join("甲.txt");
    let b = base.join("乙 #1.txt");
    fs::write(&a, "甲").unwrap();
    fs::write(&b, "乙").unwrap();
    let mut s = fresh(&private);
    open(&mut s, &a);
    open(&mut s, &b);
    let state = send(&mut s, Event::Forget);
    assert_eq!(state.revoke, [grant(&a).uri, grant(&b).uri]);
    assert!(s.state().revoke.is_empty());
    send(
        &mut s,
        Event::Revoked {
            uris: vec![grant(&a).uri],
        },
    );
    drop(s);

    let (mut s, state) = boot(&private);
    assert!(state.uris.is_empty());
    assert_eq!(state.revoke, [grant(&b).uri]);
    send(
        &mut s,
        Event::Restore {
            grants: vec![grant(&b)],
        },
    );
    assert!(!s.disk.permits(&b));
    assert_eq!(send(&mut s, Event::Forget).revoke, [grant(&b).uri]);
    send(&mut s, Event::Revoked { uris: state.revoke });
    drop(s);
    let (_, state) = boot(&private);
    assert!(state.uris.is_empty() && state.revoke.is_empty());
}

#[test]
fn choosing_a_file_again_replaces_pending_revocation_with_fresh_access() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let file = base.join("文档.txt");
    fs::write(&file, "文档").unwrap();
    let mut s = fresh(&private);
    open(&mut s, &file);
    assert_eq!(send(&mut s, Event::Forget).revoke, [grant(&file).uri]);
    open(&mut s, &file);
    shutdown(s);
    let (_, state) = boot(&private);
    assert_eq!(state.uris, [grant(&file).uri]);
    assert!(state.revoke.is_empty());
}

#[test]
fn changed_file_under_a_recovered_draft_is_not_overwritten() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let path = base.join("原文.txt");
    fs::write(&path, "正文").unwrap();
    let mut s = fresh(&private);
    open(&mut s, &path);
    input(&mut s, "修改");
    shutdown(s);
    fs::write(&path, "外部写入").unwrap();
    let stamp = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    let (mut restored, _) = boot(&private);
    rejected(
        &mut restored,
        Event::Restore {
            grants: vec![grant(&path)],
        },
    );
    assert_eq!(content(&restored), "修改正文");
    assert!(active(&restored).in_conflict());
    save(&mut restored);
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部写入");
    restored.press("escape", false, false);
    send(&mut restored, Event::Poll);
    let copy = base.join("草稿副本.txt");
    save_as(&mut restored, &copy);
    assert_eq!(fs::read_to_string(&copy).unwrap(), "修改正文");
    assert!(!active(&restored).in_conflict());
}

#[test]
fn save_as_reuses_a_clean_destination_and_protects_another_tabs_edits() {
    for dirty in [false, true] {
        let (_dir, base) = sandbox();
        let path = base.join("另存.txt");
        fs::write(&path, "原文").unwrap();
        let mut s = fresh(&base.join("private"));
        let other = open(&mut s, &path);
        if dirty {
            input(&mut s, "对方");
        }
        let id = new(&mut s);
        input(&mut s, "我的草稿");
        save_as(&mut s, &path);
        assert_eq!(active(&s).id, id);
        assert_eq!(content(&s), "我的草稿");
        assert_eq!(active(&s).is_dirty(), dirty);
        let owner = open(&mut s, &path);
        assert_eq!(owner, if dirty { other } else { id });
        assert_eq!(
            s.desktop
                .editor()
                .tabs()
                .iter()
                .filter(|d| d.path.as_ref() == Some(&path))
                .count(),
            1
        );
        if dirty {
            assert_eq!(content(&s), "对方原文");
            assert_eq!(fs::read_to_string(&path).unwrap(), "原文");
        } else {
            assert_eq!(fs::read_to_string(&path).unwrap(), "我的草稿");
        }
    }
}

#[test]
fn damaged_first_draft_does_not_block_the_second() {
    let (_dir, base) = sandbox();
    let mut s = fresh(&base);
    new(&mut s);
    input(&mut s, "第一份");
    new(&mut s);
    input(&mut s, "第二份");
    shutdown(s);
    let backups = winc_editor::backup::Backups::new(&base.join("drafts"), None).read_all();
    assert_eq!(backups.len(), 2);
    let mut bytes = fs::read(&backups[0].file).unwrap();
    *bytes.last_mut().unwrap() = 0xff;
    fs::write(&backups[0].file, &bytes).unwrap();

    // 隔离目录无法创建时，应停止写入草稿，保留原文件和仍可恢复的内容。
    let quarantine = base.join("unreadable");
    fs::write(&quarantine, []).unwrap();
    let (mut blocked, _) = boot(&base);
    rejected(&mut blocked, Event::Restore { grants: vec![] });
    assert_eq!(content(&blocked), "第二份");
    rejected(&mut blocked, Event::Checkpoint { wait: true });
    assert_eq!(fs::read(&backups[0].file).unwrap(), bytes);
    drop(blocked);
    fs::remove_file(&quarantine).unwrap();
    let (mut restored, _) = boot(&base);
    rejected(&mut restored, Event::Restore { grants: vec![] });
    assert_eq!(content(&restored), "第二份");
    assert!(active(&restored).is_dirty());
    shutdown(restored);
    let preserved: Vec<_> = fs::read_dir(quarantine)
        .unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap())
        .collect();
    assert_eq!(preserved, [bytes]);
}

#[cfg(unix)]
fn rewrite_preserving_mtime(path: &Path, content: &str, replace: bool) {
    let stamp = fs::metadata(path).unwrap().modified().unwrap();
    let target = if replace {
        path.with_extension("tmp")
    } else {
        path.to_owned()
    };
    fs::write(&target, content).unwrap();
    fs::File::options()
        .write(true)
        .open(&target)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    if replace {
        fs::rename(target, path).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn replacing_the_file_while_preserving_size_and_time_is_a_conflict() {
    let (_dir, base) = sandbox();
    let path = base.join("当前.txt");
    fs::write(&path, "内容甲").unwrap();
    let mut s = fresh(&base.join("private"));
    open(&mut s, &path);
    input(&mut s, "修改");
    rewrite_preserving_mtime(&path, "内容乙", true);
    save(&mut s);
    assert_eq!(fs::read_to_string(path).unwrap(), "内容乙");
    assert_eq!(content(&s), "修改内容甲");
    assert!(active(&s).is_dirty());
}

#[cfg(unix)]
#[test]
fn same_stamp_replacement_during_restart_cannot_overwrite_the_external_file() {
    for (replace, text) in [(true, "内容乙"), (false, "长度已变化")] {
        let (_dir, base) = sandbox();
        let private = base.join("private");
        let path = base.join("原文.txt");
        fs::write(&path, "内容甲").unwrap();
        let mut s = fresh(&private);
        open(&mut s, &path);
        input(&mut s, "修改");
        shutdown(s);
        rewrite_preserving_mtime(&path, text, replace);
        for _ in 0..2 {
            let (mut restored, _) = boot(&private);
            rejected(
                &mut restored,
                Event::Restore {
                    grants: vec![grant(&path)],
                },
            );
            assert_eq!(content(&restored), "修改内容甲");
            assert!(active(&restored).in_conflict());
            save(&mut restored);
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
            assert!(active(&restored).is_dirty());
            shutdown(restored);
        }
    }
}

#[test]
fn legacy_session_without_file_identity_keeps_its_draft_and_grant() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let path = base.join("原文.txt");
    fs::write(&path, "正文").unwrap();
    let mut s = fresh(&private);
    open(&mut s, &path);
    input(&mut s, "修改");
    shutdown(s);
    let file = private.join("session.json");
    let mut record: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let index = record["active"].as_u64().unwrap() as usize;
    let tab = record["tabs"][index].as_object_mut().unwrap();
    assert!(tab.remove("source").is_some());
    fs::write(&file, serde_json::to_vec(&record).unwrap()).unwrap();
    let (mut restored, start) = boot(&private);
    assert_eq!(start.uris, [grant(&path).uri]);
    send(
        &mut restored,
        Event::Restore {
            grants: vec![grant(&path)],
        },
    );
    assert_eq!(content(&restored), "修改正文");
    assert!(active(&restored).is_dirty());
    save(&mut restored);
    assert_eq!(fs::read_to_string(&path).unwrap(), "修改正文");
}

#[test]
fn temporary_access_is_not_reused_and_checkpoint_errors_allow_retry() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let file = base.join("临时授权.txt");
    fs::write(&file, "正文").unwrap();
    let mut s = fresh(&private);
    let mut temporary = grant(&file);
    temporary.persistent = false;
    open_grant(&mut s, temporary);
    input(&mut s, "未保存");
    let blocked = private.join("session.json");
    fs::create_dir(&blocked).unwrap();
    rejected(&mut s, Event::Checkpoint { wait: true });
    assert_eq!(content(&s), "未保存正文");
    assert!(active(&s).is_dirty());
    fs::remove_dir(blocked).unwrap();
    shutdown(s);
    let reopened = fresh(&private);
    assert!(reopened.disk.grants.is_empty());
    assert!(active(&reopened).path.is_none());
    assert_eq!(content(&reopened), "未保存正文");
    assert_eq!(fs::read_to_string(file).unwrap(), "正文");
}

#[test]
fn lossy_text_remains_read_only_and_preserves_the_original_bytes() {
    let (_dir, base) = sandbox();
    let path = base.join("受损.txt");
    let mut bytes = "中文".repeat(10).into_bytes();
    bytes.push(0xff);
    fs::write(&path, &bytes).unwrap();
    let mut s = fresh(&base.join("private"));
    open(&mut s, &path);
    assert!(active(&s).unwritable_reason().is_some());
    let before = content(&s);
    input(&mut s, "编辑");
    save(&mut s);
    assert_eq!(content(&s), before);
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn old_offsets_migrate_to_desktop_places_only_after_a_tab_loads() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let first = base.join("甲.txt");
    let second = base.join("乙.txt");
    let mut s = fresh(&private);
    for path in [&first, &second] {
        fs::write(path, "起始行\n123456\n结束行").unwrap();
        open(&mut s, path);
    }
    shutdown(s);
    let file = private.join("session.json");
    let mut old: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    old.as_object_mut().unwrap().remove("desktop");
    for tab in old["tabs"].as_array_mut().unwrap() {
        tab["anchor"] = 2.into();
        tab["head"] = 7.into();
        tab["line"] = 1.0.into();
        tab["x"] = 0.0.into();
    }
    fs::write(&file, serde_json::to_vec(&old).unwrap()).unwrap();
    for round in 0..2 {
        let (mut s, _) = boot(&private);
        send(
            &mut s,
            Event::Restore {
                grants: vec![grant(&first), grant(&second)],
            },
        );
        wait(&mut s);
        assert_eq!(active(&s).selection, Selection::point(7));
        assert_eq!(active(&s).scroll_line, 1.0);
        if round == 1 {
            next_tab(&mut s);
            assert_eq!(active(&s).selection, Selection::point(7));
            assert_eq!(active(&s).scroll_line, 1.0);
        }
        shutdown(s);
        let saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            saved["desktop"]["places"].as_array().unwrap().len(),
            round + 1
        );
        assert_eq!(saved["tabs"][0]["head"].is_null(), round == 1);
        assert!(saved["tabs"][1]["head"].is_null());
    }
}

#[test]
fn stale_desktop_state_does_not_grant_access_or_restore_a_revoked_file() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let file = base.join("不再授权.txt");
    fs::write(&file, "content").unwrap();
    let mut s = fresh(&private);
    open(&mut s, &file);
    s.desktop
        .editor_mut()
        .active_mut()
        .unwrap()
        .set_primary(Selection::point(4));
    shutdown(s);
    let state_file = private.join("session.json");
    let old: Value = serde_json::from_slice(&fs::read(&state_file).unwrap()).unwrap();
    assert_eq!(
        old["desktop"]["places"][0]["caret"],
        serde_json::json!([0, 4])
    );
    assert_eq!(
        old["desktop"]["standalone"]["files"][0],
        file.to_str().unwrap()
    );
    let (mut s, _) = boot(&private);
    rejected(&mut s, Event::Restore { grants: vec![] });
    assert!(s.desktop.editor().documents.is_empty());
    assert!(!s.disk.permits(&file));
    assert_eq!(send(&mut s, Event::Forget).revoke, [grant(&file).uri]);
    shutdown(s);
    let saved: Value = serde_json::from_slice(&fs::read(&state_file).unwrap()).unwrap();
    assert!(saved["desktop"]["places"].is_null());
    assert!(saved["desktop"]["standalone"].is_null());
}

#[test]
fn embedded_ssh_restores_offline_edits_as_drafts_without_opening_the_host() {
    let (_dir, private) = sandbox();
    let target = winc_backend::Target::new("offline-ssh").unwrap();
    let mut s = fresh(&private);
    new(&mut s);
    input(&mut s, "未保存的远端内容");
    let file = winc_backend::virtual_path(&target, b"/workspace/file.txt");
    s.desktop.editor_mut().active_mut().unwrap().path = Some(file);
    shutdown(s);

    let restored = fresh(&private);
    assert_eq!(content(&restored), "未保存的远端内容");
    assert!(active(&restored).is_dirty());
    assert!(active(&restored).path.is_none());
    assert!(!winc_backend::remote::is_connected(&target));
}

#[test]
fn authorized_nested_clone_directory_is_checked_again_on_restore() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let parent = base.join("repositories");
    let child = parent.join("clone");
    fs::create_dir_all(&child).unwrap();
    let mut s = fresh(&private);
    folder(&mut s, &parent);
    s.desktop.folder(&child).unwrap();
    shutdown(s);

    let (mut restored, _) = boot(&private);
    send(
        &mut restored,
        Event::Restore {
            grants: vec![grant(&parent)],
        },
    );
    assert_eq!(restored.desktop.editor().root(), Some(child.as_path()));
    shutdown(restored);

    #[cfg(unix)]
    {
        fs::remove_dir(&child).unwrap();
        std::os::unix::fs::symlink(&private, &child).unwrap();
        let (mut restored, _) = boot(&private);
        rejected(
            &mut restored,
            Event::Restore {
                grants: vec![grant(&parent)],
            },
        );
        assert!(restored.desktop.editor().root().is_none());
    }
}

#[test]
fn upper_case_input_in_project_search_keeps_focus_but_two_shift_taps_open_files() {
    let (_dir, base) = sandbox();
    let root = base.join("仓库");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("text.rs"), "ProjectSearch").unwrap();
    let mut s = fresh(&base.join("private"));
    folder(&mut s, &root);
    shortcut(&mut s, "f", true);
    let shift = |s: &mut Session, down| s.desktop.key("shift", false, down, false, down);
    for (first, rest) in [("P", "roject"), ("S", "earch")] {
        shift(&mut s, true);
        input(&mut s, first);
        shift(&mut s, false);
        input(&mut s, rest);
    }
    assert_eq!(s.desktop.ime_context().text, "ProjectSearch");
    s.press("escape", false, false);
    for _ in 0..2 {
        shift(&mut s, true);
        shift(&mut s, false);
    }
    choose_file(&mut s, &root.join("text.rs"));
    assert_eq!(content(&s), "ProjectSearch");
}

#[test]
fn restored_workspace_reveals_the_active_nested_file_only_when_enabled() {
    let (_dir, base) = sandbox();
    let root = base.join("仓库");
    let file = root.join("src/编辑器/definition.rs");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "fn main() {}").unwrap();
    for enabled in [true, false] {
        let private = base.join(enabled.to_string());
        let mut s = fresh(&private);
        folder(&mut s, &root);
        quick_open(&mut s, &file);
        shutdown(s);
        if !enabled {
            fs::write(
                private.join("config.json"),
                r#"{"tree":{"autoReveal":false}}"#,
            )
            .unwrap();
        }
        let (mut s, _) = boot(&private);
        send(
            &mut s,
            Event::Restore {
                grants: vec![grant(&root)],
            },
        );
        wait(&mut s);
        assert_eq!(active(&s).path.as_deref(), Some(file.as_path()));
        let workspace = s.desktop.editor().workspace.as_ref().unwrap();
        assert_eq!(
            workspace.selected_entry().is_some_and(|e| e.path == file),
            enabled
        );
    }
}
