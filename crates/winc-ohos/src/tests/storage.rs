//! 通过与 `ArkTS` 相同的请求入口验证后台读写、授权和工作区恢复。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tempfile::{TempDir, tempdir};
use winc_config::files::canonicalize;
use winc_editor::Encoding;

use super::*;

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

fn request(s: &mut Session, event: &Value) -> State {
    s.dispatch(&serde_json::to_vec(event).unwrap());
    let start = Instant::now();
    loop {
        let state = s.state().unwrap();
        if !state.busy || !state.error.is_empty() {
            return state;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "{event} 超时");
        std::thread::sleep(Duration::from_millis(1));
        s.dispatch(br#"{"op":"poll"}"#);
    }
}

fn done(s: &mut Session, event: Value) -> State {
    let state = request(s, &event);
    assert!(state.error.is_empty(), "{event} -> {}", state.error);
    state
}

fn rejected(s: &mut Session, event: Value) -> State {
    let state = request(s, &event);
    assert!(!state.error.is_empty(), "应当拒绝 {event}");
    assert!(state.saved.is_none());
    state
}

fn save_as(id: u64, file: &Path) -> Value {
    json!({"op":"save","id":id,"destination":grant(file)})
}

fn open(s: &mut Session, file: &Path) -> State {
    done(s, json!({"op":"open","grant":grant(file)}))
}

#[test]
fn folder_and_file_picker_resolve_the_same_chinese_path() {
    let (_dir, base) = sandbox();
    let root = base.join("我的项目 #1");
    let path = root.join("源码/示例 #3.rs");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "// 第一行\n// 中文🙂\n").unwrap();
    fs::write(base.join("其他.txt"), "独立文档").unwrap();
    let mut s = Session::default();
    send(&mut s, json!({"op":"folder","grant":grant(&root)}));
    let picked = done(
        &mut s,
        json!({
            "op":"pick","path":"源码/示例 #3.rs",
            "location":{"line":1,"column":3,"end":6}
        }),
    );
    assert_eq!(picked.grants, 1);
    assert_eq!(picked.line, 2);
    assert_eq!(send(&mut s, json!({"op":"copy"})).clipboard, "中文🙂");
    let again = open(&mut s, &path);
    assert_eq!(again.active, picked.active);
    assert_eq!(again.tabs.len(), picked.tabs.len());
    assert_eq!(again.grants, 2);
    rejected(&mut s, json!({"op":"pick","path":"../其他.txt"}));
    assert_eq!(
        s.editor.active().unwrap().path.as_deref(),
        Some(path.as_path())
    );
    open(&mut s, &base.join("其他.txt"));
    assert_eq!(content(&s), "独立文档");
}

#[test]
fn saved_bytes_match_desktop_for_utf8_bom_gbk_and_crlf() {
    let (_dir, base) = sandbox();
    for (codec, ending) in [("UTF-8", "\n"), ("UTF-8 BOM", "\r\n"), ("GBK", "\r\n")] {
        let path = base.join("鸿蒙.txt");
        let reference = base.join("桌面.txt");
        let encoding = Encoding::from_key(codec).unwrap();
        let original = format!("你好，世界。这是一段用 {codec} 写的中文。{ending}");
        let bytes = encoding.encode(&original).unwrap();
        fs::write(&path, &bytes).unwrap();
        fs::write(&reference, &bytes).unwrap();
        let mut desktop = Document::open(DocumentId(100), reference.clone()).unwrap();
        let mut s = Session::default();
        let opened = open(&mut s, &path);
        assert_eq!(opened.encoding, encoding::label(desktop.encoding));
        assert_eq!(opened.ending, desktop.line_ending.label());
        assert_eq!(content(&s), original);
        for (event, command) in [
            (
                json!({"op":"input","text":"改："}),
                Command::Paste("改：".into()),
            ),
            (json!({"op":"edit","name":"newline"}), Command::Newline),
        ] {
            send(&mut s, event);
            desktop.execute(command, s.view.layout.page(), s.editor.active_tab_width());
        }
        desktop.save().unwrap();
        let saved = done(&mut s, json!({"op":"save","id":opened.active}));
        assert_eq!(saved.saved, Some(opened.active));
        assert!(!s.editor.active().unwrap().is_dirty());
        let actual = fs::read(&path).unwrap();
        assert_eq!(actual, fs::read(reference).unwrap(), "{codec}");
        let expected = format!("改：{ending}{original}");
        assert_eq!(actual, encoding.encode(&expected).unwrap(), "{codec}");
        let mut reopened = Session::default();
        open(&mut reopened, &path);
        assert_eq!(content(&reopened), expected);
    }
}

#[test]
fn edits_and_tab_switches_while_saving_keep_the_new_revision_dirty() {
    let (_dir, base) = sandbox();
    let path = base.join("后台写入.txt");
    fs::write(&path, "正文").unwrap();
    let mut s = Session::default();
    let id = open(&mut s, &path).active;
    send(&mut s, json!({"op":"input","text":"第一版"}));
    let started = send(&mut s, json!({"op":"save","id":id}));
    assert!(started.busy && started.saved.is_none());
    rejected(&mut s, json!({"op":"close","id":id,"discard":true}));
    rejected(&mut s, json!({"op":"forget"}));
    // 先编辑、切换标签，再取回保存结果。无需依靠线程调度制造时序。
    send(&mut s, json!({"op":"input","text":"追加"}));
    let other = send(&mut s, json!({"op":"new"})).active;
    let saved = done(&mut s, json!({"op":"poll"}));
    assert_eq!(saved.saved, Some(id));
    assert_eq!(saved.active, other);
    assert!(saved.tabs.iter().find(|tab| tab.id == id).unwrap().dirty);
    assert_eq!(fs::read_to_string(&path).unwrap(), "第一版正文");
    send(&mut s, json!({"op":"activate","id":id}));
    assert_eq!(content(&s), "第一版追加正文");
    send(&mut s, json!({"op":"edit","name":"undo"}));
    assert_eq!(content(&s), "第一版正文");
    assert!(!s.editor.active().unwrap().is_dirty());
    send(&mut s, json!({"op":"edit","name":"redo"}));
    done(&mut s, json!({"op":"save","id":id}));
    assert_eq!(fs::read_to_string(&path).unwrap(), "第一版追加正文");
}

#[test]
fn external_rewrite_or_deletion_requires_a_separate_destination() {
    for deleted in [false, true] {
        let (_dir, base) = sandbox();
        let original = base.join("原文.txt");
        let copy = base.join("副本 #1.txt");
        fs::write(&original, "正文").unwrap();
        let mut s = Session::default();
        let id = open(&mut s, &original).active;
        send(&mut s, json!({"op":"input","text":"我的"}));
        if deleted {
            fs::remove_file(&original).unwrap();
        } else {
            fs::write(&original, "另一个程序的新内容").unwrap();
        }
        rejected(&mut s, json!({"op":"save","id":id}));
        rejected(&mut s, save_as(id, &original));
        assert!(s.editor.active().unwrap().is_dirty());
        assert_eq!(content(&s), "我的正文");
        let saved = done(&mut s, save_as(id, &copy));
        assert_eq!(saved.saved, Some(id));
        assert_eq!(s.editor.active().unwrap().path.as_ref(), Some(&copy));
        assert!(!s.editor.active().unwrap().is_dirty());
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
    let mut s = Session::default();
    let id = open(&mut s, &path).active;
    send(&mut s, json!({"op":"input","text":"编辑"}));
    for file in [&path, &target] {
        let old = fs::metadata(file).unwrap().permissions();
        let mut readonly = old.clone();
        readonly.set_readonly(true);
        fs::set_permissions(file, readonly).unwrap();
        let destination = (file == &target).then(|| grant(file));
        let failed = rejected(
            &mut s,
            json!({"op":"save","id":id,"destination":destination}),
        );
        fs::set_permissions(file, old).unwrap();
        assert_eq!(failed.grants, 1);
        assert_eq!(s.editor.active().unwrap().path.as_ref(), Some(&path));
        assert!(s.editor.active().unwrap().is_dirty());
        assert_eq!(content(&s), "编辑正文");
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), "正文");
    assert_eq!(fs::read_to_string(&target).unwrap(), "已有内容");
    // 2in1 的系统选择器可能已为另存位置创建空文件。
    fs::write(&target, []).unwrap();
    done(&mut s, save_as(id, &target));
    assert_eq!(fs::read_to_string(target).unwrap(), "编辑正文");
    assert_eq!(fs::read_to_string(path).unwrap(), "正文");
}

fn boot(folder: &Path) -> (Session, State) {
    fs::create_dir_all(folder).unwrap();
    let mut s = Session::default();
    let state = send(&mut s, json!({"op":"boot","folder":folder}));
    assert!(state.restore);
    (s, state)
}

fn fresh(folder: &Path) -> Session {
    let (mut s, state) = boot(folder);
    assert!(state.uris.is_empty());
    send(&mut s, json!({"op":"restore","grants":[]}));
    s
}

fn shutdown(mut s: Session) {
    send(&mut s, json!({"op":"checkpoint","wait":true}));
}

fn positions(s: &Session) -> Vec<(Option<PathBuf>, Selection, f64, f32, bool)> {
    s.editor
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
fn three_tabs_restore_their_order_active_draft_selections_and_scroll() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let root = base.join("项目 #1");
    fs::create_dir(&root).unwrap();
    let mut s = fresh(&private);
    let folder = grant(&root);
    let example = send(&mut s, json!({"op":"folder","grant":folder})).active;
    let mut ids = Vec::new();
    let row = format!("中文🙂{}\n", "abcd".repeat(50));
    let original = row.repeat(100);
    for i in 0..3 {
        let name = format!("文件 {i}.txt");
        fs::write(root.join(&name), &original).unwrap();
        let state = done(&mut s, json!({"op":"pick","path":name}));
        ids.push(state.active);
        if i == 1 {
            send(&mut s, json!({"op":"input","text":"草稿"}));
        }
        send(&mut s, json!({"op":"select","start":12+i,"end":5+i}));
        send(&mut s, json!({"op":"scroll","lines":i+4,"cells":i+3}));
    }
    send(&mut s, json!({"op":"close","id":example}));
    send(&mut s, json!({"op":"activate","id":ids[1]}));
    let expected = positions(&s);
    assert_eq!(expected.len(), 3);
    assert!(
        expected
            .iter()
            .all(|(_, sel, y, x, _)| sel.anchor > sel.head && *y > 0.0 && *x > 0.0)
    );
    assert!(expected[1].4);
    shutdown(s);

    let (mut restored, start) = boot(&private);
    assert_eq!(start.uris, std::slice::from_ref(&folder.uri));
    let pending = send(&mut restored, json!({"op":"restore","grants":[folder]}));
    assert!(pending.busy);
    // 部分文件还在后台打开时，窗口可能已进入后台并要求立即保存会话。
    send(&mut restored, json!({"op":"checkpoint","wait":true}));
    let state = done(&mut restored, json!({"op":"poll"}));
    assert!(!state.restore);
    assert_eq!(state.root, root.to_string_lossy());
    assert_eq!(positions(&restored), expected);
    assert_eq!(state.active, state.tabs[1].id);
    assert_eq!(content(&restored), format!("草稿{original}"));
    assert_eq!(
        fs::read_to_string(root.join("文件 1.txt")).unwrap(),
        original
    );
    rejected(&mut restored, json!({"op":"forget"}));
    assert_eq!(positions(&restored), expected);
    let id = state.active;
    rejected(&mut restored, json!({"op":"close","id":id}));
    send(&mut restored, json!({"op":"edit","name":"undo"}));
    assert_eq!(content(&restored), original);
    drop(restored);

    let (mut reopened, _) = boot(&private);
    done(&mut reopened, json!({"op":"restore","grants":[folder]}));
    assert_eq!(positions(&reopened), expected);
}

#[test]
fn missing_or_mismatched_authorization_only_restores_the_draft_as_untitled() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let root = base.join("项目");
    fs::create_dir(&root).unwrap();
    let folder = grant(&root);
    let file = root.join("草稿.txt");
    fs::write(&file, "正文").unwrap();
    fs::write(root.join("已保存.txt"), "已保存").unwrap();
    let mut s = fresh(&private);
    let example = send(&mut s, json!({"op":"folder","grant":folder})).active;
    done(&mut s, json!({"op":"pick","path":"已保存.txt"}));
    done(&mut s, json!({"op":"pick","path":"草稿.txt"}));
    send(&mut s, json!({"op":"close","id":example}));
    send(&mut s, json!({"op":"input","text":"修改"}));
    shutdown(s);

    let other = grant(&base);
    for grants in [
        vec![],
        vec![Grant {
            path: other.path.clone(),
            ..folder.clone()
        }],
        vec![Grant {
            uri: other.uri,
            ..folder.clone()
        }],
        vec![Grant {
            persistent: false,
            ..folder.clone()
        }],
    ] {
        let (mut restored, state) = boot(&private);
        assert_eq!(state.uris, std::slice::from_ref(&folder.uri));
        let state = rejected(&mut restored, json!({"op":"restore","grants":grants}));
        assert_eq!(state.grants, 0);
        assert!(state.root.is_empty());
        assert_eq!(state.tabs.len(), 1);
        assert!(state.tabs[0].path.is_empty() && state.tabs[0].dirty);
        assert_eq!(content(&restored), "修改正文");
        rejected(&mut restored, json!({"op":"save","id":state.active}));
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
    let example = send(&mut s, json!({"op":"folder","grant":grant(&root)})).active;
    open(&mut s, &file);
    send(&mut s, json!({"op":"close","id":example}));
    send(&mut s, json!({"op":"new"}));
    send(&mut s, json!({"op":"input","text":"第一版"}));
    send(&mut s, json!({"op":"checkpoint"}));
    send(&mut s, json!({"op":"input","text":"已确认"}));
    send(
        &mut s,
        json!({"op":"preview","text":"pinyin","start":-1,"end":-1}),
    );
    assert_eq!(content(&s), "第一版已确认pinyin");
    shutdown(s);

    let (mut restored, start) = boot(&private);
    let grants = [grant(&root), grant(&file)];
    assert_eq!(start.uris, [grants[0].uri.clone(), grants[1].uri.clone()]);
    done(&mut restored, json!({"op":"restore","grants":grants}));
    assert_eq!(content(&restored), "第一版已确认");
    let state = send(&mut restored, json!({"op":"forget"}));
    assert_eq!(state.uris, start.uris);
    assert_eq!(state.grants, 0);
    assert!(state.root.is_empty());
    assert_eq!(state.tabs.len(), 1);
    assert!(state.tabs[0].dirty);
    drop(restored);

    let (mut reopened, state) = boot(&private);
    assert!(state.uris.is_empty());
    let state = done(&mut reopened, json!({"op":"restore","grants":[]}));
    assert_eq!(state.grants, 0);
    assert_eq!(state.tabs.len(), 1);
    assert_eq!(content(&reopened), "第一版已确认");
}

#[test]
fn changed_file_under_a_recovered_draft_is_not_overwritten() {
    let (_dir, base) = sandbox();
    let private = base.join("private");
    let path = base.join("原文.txt");
    fs::write(&path, "正文").unwrap();
    let mut s = fresh(&private);
    open(&mut s, &path);
    send(&mut s, json!({"op":"input","text":"修改"}));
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
    let state = rejected(
        &mut restored,
        json!({"op":"restore","grants":[grant(&path)]}),
    );
    assert_eq!(content(&restored), "修改正文");
    assert!(restored.editor.active().unwrap().in_conflict());
    rejected(&mut restored, json!({"op":"save","id":state.active}));
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部写入");
    let copy = base.join("草稿副本.txt");
    done(&mut restored, save_as(state.active, &copy));
    assert_eq!(fs::read_to_string(&copy).unwrap(), "修改正文");
    assert!(!restored.editor.active().unwrap().in_conflict());
}

#[test]
fn opening_a_pending_save_as_target_cannot_duplicate_the_tab() {
    let (_dir, base) = sandbox();
    let path = base.join("另存.txt");
    fs::write(&path, []).unwrap();
    let mut s = Session::default();
    let id = send(&mut s, json!({"op":"new"})).active;
    send(&mut s, json!({"op":"input","text":"只应出现一次"}));
    let state = send(&mut s, save_as(id, &path));
    assert!(state.busy);
    // 另存为完成前，项目树或选择器也可以请求打开同一目标。
    send(&mut s, json!({"op":"new"}));
    let reopened = open(&mut s, &path);
    assert_eq!(reopened.active, id);
    assert_eq!(reopened.saved, Some(id));
    let ids: Vec<_> = s
        .editor
        .tabs()
        .iter()
        .filter(|doc| doc.path.as_ref() == Some(&path))
        .map(|doc| doc.id.0)
        .collect();
    assert_eq!(ids, [id]);
    assert_eq!(fs::read_to_string(path).unwrap(), "只应出现一次");
}

#[test]
fn damaged_first_draft_does_not_block_the_second() {
    let (_dir, base) = sandbox();
    let mut s = fresh(&base);
    let example = s.state().unwrap().active;
    send(&mut s, json!({"op":"new"}));
    send(&mut s, json!({"op":"close","id":example}));
    send(&mut s, json!({"op":"input","text":"第一份"}));
    send(&mut s, json!({"op":"new"}));
    send(&mut s, json!({"op":"input","text":"第二份"}));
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
    rejected(&mut blocked, json!({"op":"restore","grants":[]}));
    assert_eq!(content(&blocked), "第二份");
    rejected(&mut blocked, json!({"op":"checkpoint","wait":true}));
    assert_eq!(fs::read(&backups[0].file).unwrap(), bytes);
    drop(blocked);
    fs::remove_file(&quarantine).unwrap();

    let (mut restored, _) = boot(&base);
    rejected(&mut restored, json!({"op":"restore","grants":[]}));
    assert_eq!(content(&restored), "第二份");
    assert!(restored.editor.active().unwrap().is_dirty());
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
    let mut s = Session::default();
    let id = open(&mut s, &path).active;
    send(&mut s, json!({"op":"input","text":"修改"}));

    // 同步工具可在替换文件时保留原有修改时间。
    rewrite_preserving_mtime(&path, "内容乙", true);
    rejected(&mut s, json!({"op":"save","id":id}));
    assert_eq!(fs::read_to_string(path).unwrap(), "内容乙");
    assert_eq!(content(&s), "修改内容甲");
    assert!(s.editor.active().unwrap().is_dirty());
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
        send(&mut s, json!({"op":"input","text":"修改"}));
        shutdown(s);
        rewrite_preserving_mtime(&path, text, replace);
        // 二次重启后仍须保留冲突标记，直到用户选择另存为。
        for _ in 0..2 {
            let (mut restored, _) = boot(&private);
            let state = rejected(
                &mut restored,
                json!({"op":"restore","grants":[grant(&path)]}),
            );
            assert_eq!(content(&restored), "修改内容甲");
            assert!(restored.editor.active().unwrap().in_conflict());
            rejected(&mut restored, json!({"op":"save","id":state.active}));
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
            assert!(restored.editor.active().unwrap().is_dirty());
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
    send(&mut s, json!({"op":"input","text":"修改"}));
    shutdown(s);

    let file = private.join("session.json");
    let mut record: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let active = record["active"].as_u64().unwrap() as usize;
    let tab = record["tabs"][active].as_object_mut().unwrap();
    assert!(tab.remove("source").is_some());
    fs::write(&file, serde_json::to_vec(&record).unwrap()).unwrap();

    let (mut restored, start) = boot(&private);
    assert_eq!(start.uris, [grant(&path).uri]);
    let state = done(
        &mut restored,
        json!({"op":"restore","grants":[grant(&path)]}),
    );
    assert_eq!(content(&restored), "修改正文");
    assert!(restored.editor.active().unwrap().is_dirty());
    done(&mut restored, json!({"op":"save","id":state.active}));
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
    done(&mut s, json!({"op":"open","grant":temporary}));
    send(&mut s, json!({"op":"input","text":"未保存"}));
    let blocked = private.join("session.json");
    fs::create_dir(&blocked).unwrap();
    rejected(&mut s, json!({"op":"checkpoint","wait":true}));
    assert_eq!(content(&s), "未保存正文");
    assert!(s.editor.active().unwrap().is_dirty());
    fs::remove_dir(blocked).unwrap();
    shutdown(s);

    let (mut reopened, state) = boot(&private);
    assert!(state.uris.is_empty());
    let state = done(&mut reopened, json!({"op":"restore","grants":[]}));
    assert_eq!(state.grants, 0);
    assert!(reopened.editor.active().unwrap().path.is_none());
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
    let mut s = Session::default();
    let state = open(&mut s, &path);
    let tab = state
        .tabs
        .iter()
        .find(|tab| tab.id == state.active)
        .unwrap();
    assert!(tab.readonly);
    let before = content(&s);
    rejected(&mut s, json!({"op":"input","text":"编辑"}));
    rejected(&mut s, json!({"op":"save","id":state.active}));
    assert_eq!(content(&s), before);
    assert_eq!(fs::read(path).unwrap(), bytes);
}
