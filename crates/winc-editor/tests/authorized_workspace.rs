//! 用同一份 Winc 源码快照对照桌面和授权目录模式。快照放在没有上层忽略规则的临时目录。
//!
//! ```sh
//! fixture="$(mktemp -d)"
//! git archive eb3631fdc | tar -xf - -C "$fixture"
//! WINC_WORKSPACE_BASELINE="$fixture" cargo test -p winc-editor --test authorized_workspace -- --ignored --nocapture
//! ```

use std::sync::mpsc;
use std::time::Duration;

use winc_editor::{Editor, FileIndex, ProjectSearch, Query};

#[test]
#[ignore = "需将 WINC_WORKSPACE_BASELINE 指向提交 eb3631fdc 的源码快照"]
fn authorized_workspace_matches_desktop() {
    let fixture =
        std::env::var_os("WINC_WORKSPACE_BASELINE").expect("请设置 WINC_WORKSPACE_BASELINE");
    let root = winc_config::files::canonicalize(fixture).unwrap();
    let mut desktop = Editor::default();
    desktop.open_folder(&root).unwrap();
    let mut authorized = Editor::default();
    authorized.open_authorized_folder(&root, true).unwrap();
    let workspace = authorized.workspace.as_mut().unwrap();
    while let Some(scan) = workspace.take_missing() {
        assert!(workspace.apply_scan(scan.run()));
    }
    let rows = desktop.workspace.as_ref().unwrap().rows();
    assert_eq!(rows.len(), 19);
    assert_eq!(rows.len(), workspace.rows().len());
    for (left, right) in rows.iter().zip(workspace.rows()) {
        assert_eq!(left.path, right.path);
        assert_eq!(left.kind, right.kind);
    }
    println!("根目录的 {} 项一致", rows.len());

    let rules = workspace.project_rules().unwrap().clone();
    let mut index = FileIndex::collect_now(&root);
    let (tx, rx) = mpsc::channel();
    let mut scoped = FileIndex::spawn_project(&root, rules.clone(), move || tx.send(()).unwrap());
    rx.recv_timeout(Duration::from_secs(60)).unwrap();
    assert!(scoped.poll());
    assert_eq!(index.len(), 2402);
    assert_eq!(index.len(), scoped.len());
    for i in 0..index.len() {
        assert_eq!(index.file(i), scoped.file(i));
    }
    println!("索引的 {} 个文件和顺序一致", index.len());
    for (text, count) in [
        ("", 2402),
        ("projectsearch", 5),
        ("wincsearch", 50),
        (".rs", 1966),
    ] {
        assert_eq!(index.search(text), scoped.search(text), "{text}");
        assert_eq!(index.matches(), scoped.matches(), "{text}");
        assert_eq!(index.matches().unwrap_or(index.len()), count, "{text}");
        println!("快速打开 {text:?} 命中 {count} 项");
    }

    let mut total = 0;
    for text in ["ProjectSearch", "Selection::point", "工作区"] {
        let query = Query {
            text: text.into(),
            ..Query::default()
        };
        let mut search = ProjectSearch::default();
        let mut scoped = ProjectSearch::default();
        search.start(&root, &query, Vec::new(), || {});
        search.wait();
        scoped.start_project(&root, rules.clone(), &query, Vec::new(), || {});
        scoped.wait();
        assert!(!search.is_truncated() && !scoped.is_truncated());
        assert_eq!(search.total(), scoped.total(), "{text}");
        assert_eq!(search.results.len(), scoped.results.len(), "{text}");
        for (left, right) in search.results.iter().zip(&scoped.results) {
            assert_eq!(left.path, right.path, "{text}");
            assert_eq!(left.matches, right.matches, "{}", left.path.display());
        }
        println!(
            "项目搜索 {text:?} 命中 {} 个文件的 {} 处",
            search.results.len(),
            search.total()
        );
        total += search.total();
    }
    assert_eq!(total, 1042);
    println!("三次项目搜索的 {total} 处匹配一致");
}
