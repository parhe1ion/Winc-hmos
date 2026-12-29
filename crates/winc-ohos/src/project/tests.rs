use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use tempfile::tempdir;
use winc_editor::{EntryKind, FileIndex, MAX_RESULTS};

use super::*;

fn write(root: &Path, name: &str, contents: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn open(root: &Path) -> Project {
    let mut project = Project::default();
    project.set_root(root).unwrap();
    project
}

fn ready(project: &mut Project) -> Page {
    let started = Instant::now();
    loop {
        let page = project.page(0);
        assert!(page.error.is_empty(), "{}", page.error);
        if !page.busy {
            return page;
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "{} 超时",
            page.mode
        );
        thread::sleep(Duration::from_millis(2));
    }
}

fn paths(page: &Page) -> Vec<&str> {
    page.rows.iter().map(|row| row.path.as_str()).collect()
}

#[test]
fn tree_loads_only_visible_directories_and_refreshes_expanded_branches() {
    let root = tempdir().unwrap();
    for path in ["a/b/base", "c/sibling", "file10", "file2"] {
        write(root.path(), path, "ok");
    }
    let mut project = open(root.path());
    assert_eq!(paths(&ready(&mut project)), ["a", "c", "file2", "file10"]);
    assert!(project.toggle("a/b").is_err());
    assert!(project.toggle("file2").is_err());
    write(root.path(), "a/after", "ok");
    project.toggle("a").unwrap();
    let page = ready(&mut project);
    assert_eq!(
        paths(&page),
        ["a", "a/b", "a/after", "c", "file2", "file10"]
    );
    assert!(page.rows[0].expanded);
    assert_eq!(page.rows[1].depth, 1);
    project.toggle("a/b").unwrap();
    project.toggle("a").unwrap();
    assert_eq!(paths(&ready(&mut project)), ["a", "c", "file2", "file10"]);
    project.toggle("a").unwrap();
    let page = ready(&mut project);
    assert_eq!(page.rows[2].path, "a/b/base");
    assert_eq!(page.rows[2].depth, 2);
    write(root.path(), "a/b/new", "ok");
    project.refresh();
    assert_eq!(ready(&mut project).rows[3].path, "a/b/new");
}

#[test]
fn tree_keeps_ignored_entries_search_and_picker_honor_nested_repository_rules() {
    let root = tempdir().unwrap();
    for path in [
        "ignored.txt",
        "via-ignore.txt",
        ".git/state",
        ".idea/hidden.txt",
        "nested/.git/state",
        "nested/omit.txt",
        "nested/keep.txt",
        "src/code2.txt",
        "src/code10.txt",
        "hide.txt",
    ] {
        write(root.path(), path, "needle");
    }
    write(root.path(), ".gitignore", "/ignored.txt\n/nested/\n");
    write(root.path(), ".ignore", "/via-ignore.txt\n");
    write(root.path(), "nested/.gitignore", "/omit.txt\n");
    write(
        root.path(),
        ".winc/config.json",
        r#"{"files":{"exclude":["hide.txt"]}}"#,
    );
    let mut project = open(root.path());
    let page = ready(&mut project);
    let tree = paths(&page);
    assert!(tree.contains(&"ignored.txt") && tree.contains(&"via-ignore.txt"));
    assert!(!tree.contains(&"hide.txt") && !tree.contains(&".git") && !tree.contains(&".idea"));
    project.quick(".txt");
    let mut quick = ready(&mut project);
    quick.rows.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(
        paths(&quick),
        ["nested/keep.txt", "src/code10.txt", "src/code2.txt"]
    );
    project.search("Needle", &Editor::default());
    assert_eq!(
        paths(&ready(&mut project)),
        ["nested/keep.txt", "src/code2.txt", "src/code10.txt"]
    );
}

#[test]
fn concurrent_projects_keep_independent_rules_for_the_same_root() {
    let root = tempdir().unwrap();
    for name in ["a.txt", "b.txt"] {
        write(root.path(), name, "needle");
    }
    let configure = |name| {
        write(
            root.path(),
            ".winc/config.json",
            &format!(r#"{{"files":{{"exclude":["{name}"]}}}}"#),
        )
    };
    configure("a.txt");
    let mut first = open(root.path());
    ready(&mut first);
    configure("b.txt");
    let mut second = open(root.path());
    ready(&mut second);
    first.quick(".txt");
    second.quick(".txt");
    assert_eq!(paths(&ready(&mut first)), ["b.txt"]);
    assert_eq!(paths(&ready(&mut second)), ["a.txt"]);
    first.search("needle", &Editor::default());
    second.search("needle", &Editor::default());
    assert_eq!(paths(&ready(&mut first)), ["b.txt"]);
    assert_eq!(paths(&ready(&mut second)), ["a.txt"]);
    first.refresh();
    first.quick(".txt");
    assert_eq!(paths(&ready(&mut first)), ["a.txt"]);
    assert!(
        winc_editor::rules_for(first.root().unwrap())
            .1
            .patterns()
            .is_none()
    );
}

#[test]
fn dirty_document_overrides_disk_and_reports_zero_based_character_columns() {
    let root = tempdir().unwrap();
    write(root.path(), "中文.txt", "disk");
    let mut editor = Editor::default();
    editor.open(&root.path().join("中文.txt"));
    let doc = editor.active_mut().unwrap();
    assert!(doc.replace_text_range(0..4, "首行\n中🌊编辑内容".to_owned(), doc.selection));
    let mut project = open(root.path());
    project.search("编辑", &editor);
    let page = ready(&mut project);
    assert_eq!(page.total, 1);
    let row = &page.rows[0];
    assert_eq!(
        (&row.path, row.line, row.column, row.end),
        (&"中文.txt".to_owned(), 1, 2, 4)
    );
    assert_eq!(row.preview, "中🌊编辑内容");
    project.search("disk", &editor);
    assert_eq!(ready(&mut project).total, 0);
    project.search("disk", &Editor::default());
    assert_eq!(ready(&mut project).total, 1);
}

#[test]
fn cancellation_and_root_change_retire_previous_queries() {
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    write(a.path(), "old.rs", &"previous\n".repeat(MAX_RESULTS + 1));
    write(b.path(), "current.rs", "new");
    let mut project = open(a.path());
    let editor = Editor::default();
    project.search("previous", &editor);
    project.cancel();
    assert_eq!(ready(&mut project).mode, "tree");
    project.search("previous", &editor);
    project.page(0);
    project.search("missing", &editor);
    let page = ready(&mut project);
    assert_eq!((page.mode, page.total), ("search", 0));
    project.quick("old");
    project.page(0);
    project.quick("other");
    assert_eq!(ready(&mut project).total, 0);
    project.quick("old");
    project.page(0);
    project.quick("other");
    assert_eq!(ready(&mut project).total, 0);
    project.search("previous", &editor);
    project.page(0);
    project.set_root(b.path()).unwrap();
    assert_eq!(paths(&ready(&mut project)), ["current.rs"]);
    project.search("new", &editor);
    assert_eq!(paths(&ready(&mut project)), ["current.rs"]);
    project.cancel();
    assert_eq!(ready(&mut project).mode, "tree");
}

#[test]
fn pagination_and_limits_are_consistent_for_all_views() {
    let root = tempdir().unwrap();
    for i in 0..PAGE_SIZE + 3 {
        write(root.path(), &format!("file{i}"), "hit");
    }
    let mut project = open(root.path());
    let tree = ready(&mut project);
    assert_eq!(
        (tree.rows.len(), tree.total, tree.truncated),
        (PAGE_SIZE, PAGE_SIZE + 3, false)
    );
    assert_eq!(project.page(PAGE_SIZE).rows.len(), 3);
    assert!(project.page(usize::MAX).rows.is_empty());
    for query in ["", "file"] {
        project.quick(query);
        let quick = ready(&mut project);
        assert_eq!(
            (quick.rows.len(), quick.total, quick.truncated),
            (PAGE_SIZE, PAGE_SIZE, true)
        );
    }
    project.search("hit", &Editor::default());
    let found = ready(&mut project);
    assert_eq!(
        (found.rows.len(), found.total, found.truncated),
        (PAGE_SIZE, PAGE_SIZE + 3, false)
    );
    assert_eq!(project.page(PAGE_SIZE).rows.len(), 3);
    write(
        root.path(),
        "overflow",
        &"multiple\n".repeat(MAX_RESULTS + 1),
    );
    project.search("multiple", &Editor::default());
    let page = ready(&mut project);
    assert_eq!((page.total, page.truncated), (MAX_RESULTS, true));
    assert_eq!(project.page(MAX_RESULTS - 1).rows[0].line, MAX_RESULTS - 1);
}

#[test]
fn invalid_paths_cannot_replace_or_escape_the_project() {
    let root = tempdir().unwrap();
    let mut project = Project::default();
    assert!(project.resolve("file").is_err());
    assert!(project.set_root(Path::new(".")).is_err());
    write(root.path(), "dir/file", "body");
    project.set_root(root.path()).unwrap();
    assert!(project.set_root(&root.path().join("dir/file")).is_err());
    for name in [
        "",
        "/",
        "../",
        "dir",
        "dir/../dir/file",
        "/dir/file",
        "missing",
    ] {
        assert!(project.resolve(name).is_err(), "{name}");
    }
    assert_eq!(
        project.resolve("dir/file").unwrap(),
        canonicalize(root.path().join("dir/file")).unwrap()
    );
}

#[cfg(unix)]
#[test]
fn links_cannot_expose_outside_names_contents_or_configuration() {
    use std::os::unix::fs::symlink;
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    write(outside.path(), "outside.txt", "outside-secret");
    write(
        outside.path(),
        "config.json",
        r#"{"files":{"exclude":["inside.txt"]}}"#,
    );
    write(root.path(), "inside.txt", "safe");
    symlink(outside.path(), root.path().join("link")).unwrap();
    symlink(
        outside.path().join("outside.txt"),
        root.path().join("linked.txt"),
    )
    .unwrap();
    symlink(outside.path(), root.path().join(".winc")).unwrap();
    symlink(root.path(), root.path().join("loop")).unwrap();
    let mut project = open(root.path());
    assert_eq!(paths(&ready(&mut project)), ["inside.txt"]);
    assert!(project.resolve("link/outside.txt").is_err());
    assert!(project.resolve("linked.txt").is_err());
    assert!(project.toggle("link").is_err());
    project.quick("");
    assert_eq!(paths(&ready(&mut project)), ["inside.txt"]);
    project.search("outside-secret", &Editor::default());
    assert!(ready(&mut project).rows.is_empty());
    let mut desktop = FileIndex::collect_now(project.root().unwrap());
    assert!(!desktop.search("linked.txt").is_empty());
}

/// 指定同一份本地 Winc 检出目录，检查索引全集、快速打开顺序及全部搜索命中位置。
#[test]
#[ignore = "需要通过 WINC_OHOS_TEST_ROOT 指定静态 Winc 源码目录"]
fn compare_winc_workspace() {
    let root = canonicalize(std::env::var_os("WINC_OHOS_TEST_ROOT").unwrap()).unwrap();
    assert!(root.join("crates/winc-editor/src/lib.rs").is_file());
    let mut project = open(&root);
    let tree = ready(&mut project);
    let desktop_tree = winc_editor::list_dir(&root).unwrap();
    assert_eq!(tree.total, desktop_tree.len());
    for (entry, row) in desktop_tree.iter().zip(&tree.rows) {
        assert_eq!(entry.name, row.name);
        assert_eq!(entry.kind == EntryKind::Dir, row.dir);
    }
    let mut desktop = FileIndex::collect_now(&root);
    let mut confined = FileIndex::spawn_project(&root, project.rules.clone(), || {});
    let started = Instant::now();
    while !confined.is_ready() {
        confined.poll();
        assert!(started.elapsed() < Duration::from_secs(60));
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(desktop.len(), confined.len());
    assert!(!desktop.truncated() && !confined.truncated());
    for id in 0..desktop.len() {
        assert_eq!(desktop.file(id), confined.file(id));
    }
    println!("根目录 {} 项，索引 {} 个文件", tree.total, desktop.len());
    for needle in ["", "projectsearch", "wincsearch", ".rs"] {
        project.quick(needle);
        let page = ready(&mut project);
        let hits = desktop.search(needle);
        let baseline: Vec<_> = hits
            .iter()
            .map(|id| desktop.file(*id).unwrap().path)
            .collect();
        assert_eq!(paths(&page), baseline);
        let total = desktop.matches().unwrap_or(desktop.len());
        assert_eq!(page.truncated, total > page.rows.len());
        println!(
            "快速打开「{needle}」命中 {total} 个文件，返回 {} 条",
            page.total
        );
    }
    for needle in ["ProjectSearch", "Selection::point", "工作区"] {
        let mut desktop = ProjectSearch::default();
        let query = Query {
            text: needle.into(),
            ..Query::default()
        };
        desktop.start(&root, &query, Vec::new(), || {});
        desktop.wait();
        project.search(needle, &Editor::default());
        let first = ready(&mut project);
        assert!(!first.truncated && !desktop.is_truncated());
        assert_eq!(first.total, desktop.total());
        let mut rows = first.rows;
        while rows.len() < first.total {
            let next = project.page(rows.len());
            assert!(!next.busy && !next.rows.is_empty());
            rows.extend(next.rows);
        }
        let mut actual = rows.into_iter();
        for file in &desktop.results {
            for hit in &file.matches {
                let row = actual.next().unwrap();
                assert_eq!(row.path, file.relative);
                assert_eq!(row.line, hit.line);
                assert_eq!(row.column..row.end, hit.cols);
                assert_eq!(row.preview, hit.preview);
            }
        }
        assert!(actual.next().is_none());
        println!(
            "项目搜索「{needle}」命中 {} 处，分布在 {} 个文件",
            desktop.total(),
            desktop.results.len()
        );
    }
}

#[cfg(unix)]
#[test]
fn delayed_jobs_do_not_follow_a_replaced_project_root() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let root = dir.path().join("project");
    write(&root, "original.txt", "inside");
    let outside = dir.path().join("other");
    write(&outside, "outside.txt", "external");
    let mut project = open(&root);
    ready(&mut project);
    fs::rename(&root, dir.path().join("moved")).unwrap();
    symlink(&outside, &root).unwrap();
    project.quick("outside");
    let quick = ready(&mut project);
    project.search("external", &Editor::default());
    let search = ready(&mut project);
    assert!(
        quick.rows.is_empty() && search.rows.is_empty(),
        "{quick:?} {search:?}"
    );
    assert!(project.resolve("outside.txt").is_err());
}

#[test]
fn local_git_excludes_apply_without_inheriting_ignore_files_outside_the_root() {
    let outer = tempdir().unwrap();
    let root = outer.path().join("project");
    write(outer.path(), ".ignore", "/project/kept.txt\n");
    write(&root, ".git/info/exclude", "/removed.txt\n");
    write(&root, "removed.txt", "needle");
    write(&root, "kept.txt", "needle");
    let mut project = open(&root);
    project.quick(".txt");
    assert_eq!(paths(&ready(&mut project)), ["kept.txt"]);
    project.search("needle", &Editor::default());
    assert_eq!(paths(&ready(&mut project)), ["kept.txt"]);
}
