//! 文件树 [`Workspace`] 的测试：按变化只重读受影响的目录、改名与移动保持展开、复制不覆盖、
//! 选中跟随行变化、按需展开的缓存，以及连续单子目录的合并显示和递归展开。

use std::fs;

use super::*;

#[test]
fn authorized_tree_picker_and_search_share_local_rules() {
    use crate::{Editor, FileIndex, ProjectSearch, Query};
    let base = crate::test_util::scratch("authorized-project");
    let root = base.join("project");
    fs::create_dir_all(root.join(".winc")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(base.join(".ignore"), "src/\n").unwrap();
    fs::write(
        root.join(".winc/config.json"),
        r#"{"files":{"exclude":["hidden.txt"]}}"#,
    )
    .unwrap();
    fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
    for name in ["src/inside.txt", "hidden.txt", "ignored.txt"] {
        fs::write(root.join(name), "needle").unwrap();
    }
    // 同一进程中的普通桌面窗口登记了不同的规则。
    winc_search::set_exclude(&root, Some(&[String::from("src")]));
    let mut editor = Editor::default();
    editor.open_authorized_folder(&root, true).unwrap();
    let ws = editor.workspace.as_mut().unwrap();
    assert!(ws.rows().is_empty());
    let scan = ws.take_missing().unwrap();
    assert!(ws.apply_scan(scan.run()));
    assert!(ws.rows().iter().any(|row| row.name == "ignored.txt"));
    assert!(!ws.rows().iter().any(|row| row.name == "hidden.txt"));
    assert!(!ws.can_add_folder(&base));
    assert!(ws.add_folder(&base).is_err());
    let fetch = ws.fetch_to_expand_all().unwrap();
    let expansion = ws.adopt(fetch.run()).unwrap();
    ws.expand_all(expansion.dirs);
    assert!(ws.rows().iter().any(|row| row.name == "inside.txt"));
    let rules = ws.project_rules().unwrap().clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let mut index = FileIndex::spawn_project(&root, rules.clone(), move || tx.send(()).unwrap());
    rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    assert!(index.poll());
    let hits = index.search_with_opened(".txt", [root.join("ignored.txt").as_path()].into_iter());
    assert_eq!(hits.len(), 1);
    assert_eq!(
        index.absolute(hits[0]).unwrap(),
        root.join("src/inside.txt")
    );
    let mut search = ProjectSearch::default();
    let query = Query {
        text: "needle".into(),
        ..Query::default()
    };
    search.start_project(&root, rules, &query, Vec::new(), || {});
    search.wait();
    assert_eq!(search.total(), 1);
    assert_eq!(search.results[0].relative, "src/inside.txt");
    let earlier = ws.path_check();
    let user = [String::from("src")];
    assert!(ws.refresh_project_rules(Some(&user)));
    assert!(!ws.refresh_project_rules(Some(&user)));
    assert!(!earlier(&root));
    assert!(!index.covers_project(&root, ws.project_rules().unwrap()));
    let scan = ws.take_missing().unwrap();
    ws.apply_scan(scan.run());
    assert!(
        !ws.rows()
            .iter()
            .any(|row| row.name == "src" || row.name == "hidden.txt")
    );
    assert!(winc_search::excluded(&root.join("src"), true));
    winc_search::set_exclude(&root, None);
    fs::remove_dir_all(base).unwrap();
}

#[cfg(unix)]
#[test]
fn authorized_tree_rejects_writes_through_links_and_after_closing() {
    use std::os::unix::fs::symlink;
    let base = crate::test_util::scratch("authorized-write");
    let (root, other) = (base.join("project"), base.join("other"));
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("secret"), "original").unwrap();
    symlink(&other, root.join("link")).unwrap();
    let mut editor = crate::Editor::default();
    editor.open_authorized_folder(&root, false).unwrap();
    let ws = editor.workspace.as_mut().unwrap();
    let inside = ws.create_file(&root, "src/new.txt", b"hello").unwrap();
    assert_eq!(fs::read_to_string(&inside).unwrap(), "hello");
    let listed = crate::Prompt::project_paths(&root, 10, ws.project_rules().unwrap()).unwrap();
    assert_eq!(listed, std::slice::from_ref(&inside));
    let prompt = crate::Prompt::collect_checked(
        vec![crate::PromptFile {
            path: root.join("link/secret"),
            name: "secret".into(),
            unsaved: None,
        }],
        ws.path_check(),
    );
    assert_eq!(prompt.skipped, 1);
    assert!(prompt.text.is_empty());
    assert!(ws.create_file(&root, "link/leak", b"hidden").is_err());
    assert!(ws.rename(&root.join("link/secret"), "moved").is_err());
    assert!(ws.copy_into(&other.join("secret"), &root).is_err());
    assert!(ws.move_into(&inside, &root.join("link")).is_err());
    let create = ws.prepare_create(&root);
    editor.workspace = None;
    assert!(create("late", EntryKind::File, b"").is_err());
    assert!(inside.is_file());
    assert!(!root.join("late").exists());
    assert!(!root.join("secret").exists());
    assert!(!other.join("leak").exists());
    assert_eq!(
        fs::read_to_string(other.join("secret")).unwrap(),
        "original"
    );
    fs::remove_dir_all(base).unwrap();
}

#[cfg(unix)]
#[test]
fn authorized_tree_rechecks_queued_directories_and_rejects_previous_results() {
    use std::os::unix::fs::symlink;
    let base = crate::test_util::scratch("authorized-queue");
    let (root, other) = (base.join("project"), base.join("outside"));
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("secret"), "outside").unwrap();
    fs::write(
        other.join("config.json"),
        r#"{"files":{"exclude":["src"]}}"#,
    )
    .unwrap();
    symlink(&other, root.join(".winc")).unwrap();
    symlink(other.join("secret"), root.join("link")).unwrap();
    let mut editor = crate::Editor::default();
    editor.open_authorized_folder(&root, false).unwrap();
    let ws = editor.workspace.as_mut().unwrap();
    assert_eq!(ws.rows().len(), 1);
    assert_eq!(ws.rows()[0].name, "src");
    assert!(!ws.permits_path(&root.join("../outside/secret")));
    assert!(!ws.permits_path(&root.join("link")));
    let fetch = ws.fetch_to_expand(0, true).unwrap();
    let reveal = ws.fetch_to_reveal(&root.join("src/secret")).unwrap();
    let scan = ws.scan(None).run();
    let check = ws.path_check();
    assert!(check(&root));
    fs::remove_dir(root.join("src")).unwrap();
    symlink(&other, root.join("src")).unwrap();
    let expansion = ws.adopt(fetch.run()).unwrap();
    assert!(expansion.dirs.is_empty());
    ws.adopt(reveal.run()).unwrap();
    ws.expand_dirs(0, expansion.dirs);
    assert!(!ws.rows().iter().any(|row| row.name == "secret"));
    assert!(
        editor
            .open_authorized_folder(&root.join("src"), false)
            .is_err()
    );
    editor.open_authorized_folder(&root, true).unwrap();
    assert!(!check(&root));
    let ws = editor.workspace.as_mut().unwrap();
    let queued = ws.take_missing().unwrap();
    assert!(!ws.apply_scan(scan));
    fs::rename(&root, base.join("previous")).unwrap();
    symlink(&other, &root).unwrap();
    ws.apply_scan(queued.run());
    assert!(ws.rows().is_empty());
    assert!(ws.take_open_failure());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn rename_keeps_expansion_and_rejects_bad_names() {
    let root = crate::test_util::scratch("ws-rename");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();
    fs::write(root.join("readme.md"), "").unwrap();
    fs::write(root.join("other.md"), "").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    ws.set_compact(false);
    let root = ws.root.clone();
    ws.reveal(&root.join("src/deep/x.py"));

    // 目录改名：已展开的子目录仍然展开，并选中新名字所在的行。
    let lib = ws.rename(&root.join("src"), "lib").unwrap();
    assert_eq!(lib, root.join("lib"));
    assert!(root.join("lib/deep/x.py").is_file());
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["lib", "deep", "x.py", "other.md", "readme.md"]);
    assert_eq!(ws.selected_entry().unwrap().path, lib);

    // 只改大小写。
    let upper = ws.rename(&root.join("readme.md"), "README.md").unwrap();
    assert!(ws.rows().iter().any(|e| e.name == "README.md"));
    assert_eq!(upper, root.join("README.md"));

    // 重名、空名字、含斜杠、根目录本身都被拒绝，原文件保持不变。
    for bad in ["other.md", "", "  ", "a/b", "..", "."] {
        assert!(ws.rename(&upper, bad).is_err(), "{bad:?}");
    }
    assert!(ws.rename(&root, "x").is_err());
    assert!(upper.is_file());

    // 同名：什么都不做。
    assert_eq!(ws.rename(&upper, "README.md").unwrap(), upper);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn move_into_keeps_expansion_and_refuses_what_cannot_be_moved() {
    let root = crate::test_util::scratch("ws-move");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();
    fs::write(root.join("readme.md"), "a").unwrap();
    fs::write(root.join("lib/readme.md"), "b").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    ws.set_compact(false);
    let root = ws.root.clone();
    ws.reveal(&root.join("src/deep/x.py"));

    // 目录移入另一个目录：其中已展开的子目录仍然展开，树展开到新位置并选中它。
    let moved = ws.move_into(&root.join("src"), &root.join("lib")).unwrap();
    assert_eq!(moved, root.join("lib/src"));
    assert!(root.join("lib/src/deep/x.py").is_file());
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        ["lib", "src", "deep", "x.py", "readme.md", "readme.md"]
    );
    assert_eq!(ws.selected_entry().unwrap().path, moved);

    // 移回根目录。已在目标目录中时什么都不做。
    let back = ws.move_into(&moved, &root).unwrap();
    assert_eq!(back, root.join("src"));
    assert_eq!(ws.move_into(&back, &root).unwrap(), back);

    // 不能移入自身及其子目录，根目录本身不能移动，同名项不被覆盖。
    assert!(ws.move_into(&back, &back).is_err());
    assert!(ws.move_into(&back, &back.join("deep")).is_err());
    assert!(ws.move_into(&root, &back).is_err());
    let clash = ws.move_into(&root.join("readme.md"), &root.join("lib"));
    assert_eq!(clash.unwrap_err().to_string(), "「lib」中已有同名项");
    assert_eq!(fs::read_to_string(root.join("lib/readme.md")).unwrap(), "b");
    assert!(root.join("readme.md").is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn copy_into_copies_folders_and_never_overwrites() {
    let base = crate::test_util::scratch("ws-copy");
    let (root, outside) = (base.join("project"), base.join("outside"));
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::create_dir_all(outside.join("assets/icons")).unwrap();
    fs::write(root.join("lib/readme.md"), "old").unwrap();
    fs::write(outside.join("readme.md"), "new").unwrap();
    fs::write(outside.join("assets/icons/a.svg"), "<svg/>").unwrap();
    let mut ws = Workspace::open(&root).unwrap();
    let root = ws.root.clone();

    // 复制文件：原文件还在，树展开到副本并选中它。
    let copied = ws.copy_into(&outside.join("readme.md"), &root).unwrap();
    assert_eq!(copied, root.join("readme.md"));
    assert_eq!(fs::read_to_string(&copied).unwrap(), "new");
    assert!(outside.join("readme.md").is_file());
    assert_eq!(ws.selected_entry().unwrap().path, copied);

    // 同名项不被覆盖，副本依次改名。
    let second = ws
        .copy_into(&outside.join("readme.md"), &root.join("lib"))
        .unwrap();
    assert_eq!(second, root.join("lib/readme 2.md"));
    assert_eq!(
        fs::read_to_string(root.join("lib/readme.md")).unwrap(),
        "old"
    );
    let third = ws
        .copy_into(&outside.join("readme.md"), &root.join("lib"))
        .unwrap();
    assert_eq!(third, root.join("lib/readme 3.md"));

    // 复制目录：连同其中的内容；不能复制进自身内部，也不能复制到工作区外。
    let assets = ws
        .copy_into(&outside.join("assets"), &root.join("lib"))
        .unwrap();
    assert!(assets.join("icons/a.svg").is_file());
    let lib = root.join("lib");
    assert!(ws.copy_into(&lib, &lib.join("assets")).is_err());
    assert!(ws.copy_into(&root.join("readme.md"), &outside).is_err());

    let _ = fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn renaming_onto_a_different_file_that_differs_only_in_case_is_refused() {
    let root = crate::test_util::scratch("ws-case");
    fs::write(root.join("makefile"), "lower").unwrap();
    // 在不区分大小写的文件系统上，这里写入的是同一个文件，无法覆盖被测情形。
    if fs::write(root.join("Makefile"), "upper").is_ok()
        && fs::read_to_string(root.join("makefile")).unwrap() == "lower"
    {
        let mut ws = Workspace::open(&root).unwrap();
        let root = ws.root.clone();
        assert!(ws.rename(&root.join("makefile"), "Makefile").is_err());
        assert_eq!(fs::read_to_string(root.join("Makefile")).unwrap(), "upper");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_case_only_rename_does_not_replace_another_entry() {
    let root = crate::test_util::scratch("ws-case-other");
    let (from, other) = (root.join("a"), root.join("b"));
    fs::write(&from, "from").unwrap();
    fs::write(&other, "other").unwrap();
    assert!(rename_case(&from, other.clone(), false).is_err());
    assert_eq!(fs::read_to_string(&from).unwrap(), "from");
    assert_eq!(fs::read_to_string(&other).unwrap(), "other");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn lazy_expand_cache_and_reveal() {
    let root = crate::test_util::scratch("ws");
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join("README.md"), "").unwrap();
    fs::write(root.join("src/main.py"), "").unwrap();
    fs::write(root.join("src/deep/x.py"), "").unwrap();

    let mut ws = Workspace::open(&root).unwrap();
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["src", "README.md"]);

    ws.toggle(0);
    let names: Vec<_> = ws
        .rows()
        .iter()
        .map(|e| (e.name.as_str(), e.depth))
        .collect();
    assert_eq!(
        names,
        vec![("src", 0), ("deep", 1), ("main.py", 1), ("README.md", 0)]
    );

    // 缓存生效：磁盘上新增的文件在 `refresh` 之前看不到。
    fs::write(root.join("src/new.py"), "").unwrap();
    ws.toggle(0);
    ws.toggle(0);
    assert_eq!(ws.rows().len(), 4);
    ws.refresh();
    assert_eq!(ws.rows().len(), 5);

    let target = winc_config::files::canonicalize(root.join("src/deep/x.py")).unwrap();
    ws.reveal(&target);
    assert_eq!(
        ws.selected.map(|i| ws.rows()[i].name.as_str()),
        Some("x.py")
    );
    // 每一行记着上级和子孙的范围，应与按缩进推算的结果一致。
    let rows = ws.rows();
    for (i, e) in rows.iter().enumerate() {
        let parent = rows[..i].iter().rposition(|p| p.depth < e.depth);
        assert_eq!(e.parent, parent.filter(|_| e.depth > 0), "{}", e.name);
        let end = i
            + 1
            + rows[i + 1..]
                .iter()
                .take_while(|c| c.depth > e.depth)
                .count();
        assert_eq!(e.end, end, "{}", e.name);
    }

    // 新建：选中文件时建在它旁边，可以带多级目录，已存在时不覆盖。
    let dir = ws.target_dir();
    assert_eq!(dir, ws.root.join("src/deep"));
    let made = ws.create(&dir, "a/b.py", EntryKind::File).unwrap();
    assert_eq!(made, ws.root.join("src/deep/a/b.py"));
    assert_eq!(ws.selected_entry().map(|e| e.name.as_str()), Some("b.py"));
    assert!(ws.create(&dir, "a/b.py", EntryKind::File).is_err());
    assert!(ws.create(&dir, "../x", EntryKind::Dir).is_err());
    ws.create(&ws.root.clone(), "docs", EntryKind::Dir).unwrap();
    assert!(ws.root.join("docs").is_dir());

    // 全部折叠后选中最外层的目录。
    ws.reveal(&made);
    ws.collapse_all();
    let names: Vec<_> = ws.rows().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["docs", "src", "README.md"]);
    assert_eq!(ws.selected_entry().map(|e| e.name.as_str()), Some("src"));

    // 多目录工作区中，全部折叠同时收起所有顶层目录行。
    let extra = crate::test_util::scratch("ws-tree-extra");
    fs::create_dir_all(extra.join("sub")).unwrap();
    fs::write(extra.join("sub/file.rs"), "").unwrap();
    ws.add_folder(&extra).unwrap();
    ws.reveal(&extra.join("sub/file.rs"));
    assert!(ws.rows().len() > 2);
    ws.collapse_all();
    assert_eq!(ws.rows().len(), 2);
    assert!(ws.rows().iter().all(|e| !e.expanded));
    fs::remove_dir_all(&extra).unwrap();

    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn hide_hidden_files_is_view_only_and_reversible() {
    let root = crate::test_util::scratch("ws-tree-hidden");
    fs::create_dir_all(root.join(".github/workflows")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join(".env"), "A=1\n").unwrap();
    fs::write(root.join("README.md"), "hi\n").unwrap();

    let mut ws = Workspace::open(&root).unwrap();
    let names =
        |ws: &Workspace| -> Vec<String> { ws.rows().iter().map(|e| e.name.clone()).collect() };
    assert!(names(&ws).iter().any(|n| n == ".github"));
    assert!(names(&ws).iter().any(|n| n == ".env"));

    ws.set_hide_hidden(true);
    assert!(!names(&ws).iter().any(|n| n == ".github"));
    assert!(!names(&ws).iter().any(|n| n == ".env"));
    assert!(names(&ws).iter().any(|n| n == "src"));
    assert!(names(&ws).iter().any(|n| n == "README.md"));

    ws.set_hide_hidden(false);
    assert!(names(&ws).iter().any(|n| n == ".github"));
    assert!(names(&ws).iter().any(|n| n == ".env"));

    fs::remove_dir_all(&root).unwrap();
}
