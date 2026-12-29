//! 只在隔离的应用目录中模拟保存中断和连续两次启动。

use super::*;
use crate::ohos::{Event, Session, disk::Grant};
use tempfile::{TempDir, tempdir};
use winc_core::Lines;
use winc_editor::Encoding;

const EDITED: &str = ".edited-中文 #1.txt.winc-0123456789abcdef";
const ORIGINAL: &str = ".original-中文 #1.txt.winc-abcdef0123456789";

fn sample() -> (TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let private = winc_config::files::canonicalize(dir.path())
        .unwrap()
        .join("private");
    fs::create_dir_all(private.join("document-backups")).unwrap();
    (dir, private)
}

fn ready(private: &Path, stem: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = private
        .join("document-backups")
        .join(format!("{stem}.{}.ok", bytes.len()));
    fs::write(&path, bytes).unwrap();
    path
}

fn restart(private: &Path) -> (Session, String) {
    let mut session = Session::new(private, false).unwrap();
    session.dispatch(Event::Restore { grants: vec![] });
    let message = session.state().error;
    (session, message)
}

fn bytes(doc: &Document) -> Vec<u8> {
    let text = doc.text();
    doc.encoding
        .encode(&text.substring(0, text.end_pos()))
        .unwrap()
}

#[test]
fn copies_restore_as_separate_untitled_drafts_with_their_original_encodings() {
    let (_dir, private) = sample();
    let disk = private.parent().unwrap().join("中文 #1.txt");
    fs::write(&disk, "外部内容").unwrap();
    let new = Encoding::Utf8Bom.encode("未保存的中文🙂\r\n").unwrap();
    let old = Encoding::from_key("GBK")
        .unwrap()
        .encode("这是保存前的中文原文。\r\n")
        .unwrap();
    let edited = ready(&private, EDITED, &new);
    let original = ready(&private, ORIGINAL, &old);
    for first in [true, false] {
        let (mut s, message) = restart(&private);
        if first {
            assert_eq!(message, t!("ohos-recovered-notice"));
        } else {
            assert!(message.is_empty());
        }
        assert!(!edited.exists() && !original.exists());
        assert_eq!(s.desktop.editor().tabs().len(), 2);
        for (stem, content) in [(EDITED, &new), (ORIGINAL, &old)] {
            let doc = s
                .desktop
                .editor()
                .tabs()
                .iter()
                .find(|doc| doc.untitled_name == title(stem))
                .unwrap();
            assert!(doc.path.is_none() && doc.is_dirty());
            assert_eq!(bytes(doc), *content);
        }
        assert!(s.disk.grants.is_empty());
        if first {
            s.checkpoint(true).unwrap();
        } else {
            let target = private.parent().unwrap().join("恢复副本.txt");
            let content = bytes(s.desktop.editor().active().unwrap());
            s.press("s", true, false);
            assert_eq!(s.state().panel.unwrap().kind, "save");
            let grant = Grant {
                path: target.clone(),
                uri: "file://docs/recovered.txt".into(),
                persistent: true,
            };
            s.dispatch(Event::Picked {
                grant: Some(grant.clone()),
            });
            assert!(s.state().error.is_empty());
            assert_eq!(fs::read(target).unwrap(), content);
            s.checkpoint(true).unwrap();
            drop(s);
            let mut again = Session::new(&private, false).unwrap();
            again.dispatch(Event::Restore {
                grants: vec![grant],
            });
            assert!(again.state().error.is_empty());
            let tabs = again.desktop.editor().tabs();
            assert_eq!(tabs.len(), 2);
            assert_eq!(tabs.iter().filter(|doc| doc.path.is_none()).count(), 1);
        }
        assert_eq!(fs::read_to_string(&disk).unwrap(), "外部内容");
    }
}

#[test]
fn interrupted_import_does_not_duplicate_or_replace_an_existing_draft() {
    let (_dir, private) = sample();
    let source = ready(&private, EDITED, b"edit");
    let (first, _) = restart(&private);
    drop(first);
    // 模拟草稿已写好，应用还没来得及清理源副本。
    fs::write(&source, b"edit").unwrap();
    let (mut session, message) = restart(&private);
    assert!(message.is_empty() && !source.exists());
    assert_eq!(session.desktop.editor().tabs().len(), 1);
    session.desktop.commit("追加".into());
    session.checkpoint(true).unwrap();
    drop(session);

    fs::write(&source, b"edit").unwrap();
    let (restored, message) = restart(&private);
    assert_eq!(message, t!("ohos-recovery-incomplete"));
    assert_eq!(restored.desktop.editor().tabs().len(), 1);
    assert_eq!(
        bytes(restored.desktop.editor().active().unwrap()),
        "追加edit".as_bytes()
    );
    assert_eq!(fs::read(source).unwrap(), b"edit");
}

#[test]
fn incomplete_or_unreadable_copies_stay_private() {
    let (_dir, private) = sample();
    let dir = private.join("document-backups");
    let legacy = dir.join(format!("{EDITED}.tmp"));
    let short = dir.join(format!("{ORIGINAL}.500.ok"));
    fs::write(&legacy, "未完成").unwrap();
    fs::write(&short, b"part").unwrap();
    let binary = ready(&private, ORIGINAL, b"data\0test");
    let invalid = ready(&private, EDITED, b"\xef\xbb\xbf\xff");
    let large = winc_editor::LARGE_FILE + 1;
    let oversized = dir.join(format!("{EDITED}.{large}.ok"));
    fs::File::create(&oversized)
        .unwrap()
        .set_len(large)
        .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&legacy, dir.join(format!("{EDITED}.9.ok"))).unwrap();
    let (s, message) = restart(&private);
    assert_eq!(message, t!("ohos-recovery-incomplete"));
    assert!(s.desktop.editor().tabs().is_empty());
    assert_eq!(fs::read_to_string(legacy).unwrap(), "未完成");
    assert_eq!(fs::read(short).unwrap(), b"part");
    assert_eq!(fs::read(binary).unwrap(), b"data\0test");
    assert_eq!(fs::read(invalid).unwrap(), b"\xef\xbb\xbf\xff");
    assert_eq!(fs::metadata(oversized).unwrap().len(), large);
}

#[test]
fn failed_draft_write_keeps_source_and_empty_bom_survives_another_restart() {
    let (_dir, private) = sample();
    let source = ready(&private, EDITED, b"\xef\xbb\xbf");
    let draft_dir = private.join("drafts/empty");
    fs::create_dir_all(draft_dir.parent().unwrap()).unwrap();
    fs::write(&draft_dir, []).unwrap();
    let (s, message) = restart(&private);
    assert_eq!(message, t!("ohos-recovery-incomplete"));
    assert_eq!(fs::read(&source).unwrap(), b"\xef\xbb\xbf");
    drop(s);
    fs::remove_file(draft_dir).unwrap();
    let (mut s, message) = restart(&private);
    assert_eq!(message, t!("ohos-recovered-notice"));
    assert!(!source.exists());
    s.checkpoint(true).unwrap();
    drop(s);
    let (mut second, message) = restart(&private);
    assert!(message.is_empty());
    assert_eq!(
        bytes(second.desktop.editor().active().unwrap()),
        b"\xef\xbb\xbf"
    );
    second.press("s", true, false);
    assert_eq!(second.state().panel.unwrap().kind, "save");
}
