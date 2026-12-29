//! `editorconfig` 的测试：通配模式的匹配规则、逐级向上查找与优先级、只写一半的缩进设置、
//! 保存前的清理。

use std::fs;

use super::*;

#[test]
fn authorized_file_skips_neighboring_config_on_load_save_and_move() {
    let dir = crate::test_util::scratch("single-file");
    fs::write(
        dir.join(".editorconfig"),
        "root = true\n[*]\ntrim_trailing_whitespace = true\n",
    )
    .unwrap();
    let file = dir.join("file.txt");
    fs::write(&file, "text  ").unwrap();
    let mut editor = crate::Editor::for_authorized_files();
    let index = editor.open(&file);
    let doc = &mut editor.documents[index];
    assert_eq!(doc.editorconfig, FileConfig::default());
    assert!(!doc.tidy_for_save(None, false, SaveDefaults::default()));
    let copy = dir.join("copy.txt");
    assert!(!doc.tidy_for_save(Some(&copy), false, SaveDefaults::default()));
    doc.save_as(copy.clone()).unwrap();
    assert_eq!(doc.editorconfig, FileConfig::default());
    assert_eq!(fs::read_to_string(&copy).unwrap(), "text  ");
    doc.moved_to(file);
    assert_eq!(doc.editorconfig, FileConfig::default());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn authorized_editorconfig_stops_at_the_current_workspace() {
    let dir = crate::test_util::scratch("project");
    let root = dir.join("project");
    let nested = root.join("src");
    fs::create_dir_all(&nested).unwrap();
    fs::write(
        dir.join(".editorconfig"),
        "root = true\n[*]\ntrim_trailing_whitespace = true\n",
    )
    .unwrap();
    fs::write(
        root.join(".editorconfig"),
        "[*]\ninsert_final_newline = true\n",
    )
    .unwrap();
    let file = nested.join("file.txt");
    fs::write(&file, "text  ").unwrap();
    let mut desktop = crate::Editor::default();
    desktop.open(&file);
    let config = &desktop.active().unwrap().editorconfig;
    assert_eq!(config.trim_trailing_whitespace, Some(true));
    assert_eq!(config.insert_final_newline, Some(true));

    let mut editor = crate::Editor::default();
    editor.open_authorized_folder(&root, true).unwrap();
    let index = editor.open(&file);
    let config = &editor.documents[index].editorconfig;
    assert_eq!(config.trim_trailing_whitespace, None);
    assert_eq!(config.insert_final_newline, Some(true));
    editor
        .workspace
        .as_mut()
        .unwrap()
        .refresh_project_rules(Some(&[]));
    let doc = &mut editor.documents[index];
    assert!(doc.tidy_for_save(None, false, SaveDefaults::default()));
    assert_eq!(doc.text_range(0, 100).unwrap(), "text  \n");

    let other = nested.join("other.txt");
    fs::write(&other, "other").unwrap();
    let pending = editor.open_tab(&other);
    let job = editor.begin_load(pending).unwrap();
    editor.workspace = None;
    let loaded = editor.finish_load(job.run()).unwrap();
    assert_eq!(editor.documents[loaded].editorconfig, FileConfig::default());
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn authorized_editorconfig_rejects_external_links_and_a_replaced_root() {
    use std::os::unix::fs::symlink;
    let dir = crate::test_util::scratch("linked");
    let root = dir.join("project");
    let other = dir.join("outside");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&other).unwrap();
    fs::write(
        other.join(".editorconfig"),
        "[*]\ninsert_final_newline = true\n",
    )
    .unwrap();
    symlink(other.join(".editorconfig"), root.join(".editorconfig")).unwrap();
    let file = root.join("file.txt");
    fs::write(&file, "text").unwrap();
    let mut editor = crate::Editor::for_authorized_files();
    editor.open_authorized_folder(&root, false).unwrap();
    let index = editor.open(&file);
    let doc = &mut editor.documents[index];
    assert_eq!(doc.editorconfig, FileConfig::default());
    fs::rename(&root, dir.join("previous")).unwrap();
    symlink(&other, &root).unwrap();
    assert!(!doc.tidy_for_save(None, false, SaveDefaults::default()));
    assert_eq!(doc.editorconfig, FileConfig::default());
    fs::remove_dir_all(dir).unwrap();
}

/// 设置中的保存清理（#1237）：`.editorconfig` 没写的项按设置；Markdown 不删行尾空白（行尾两个
/// 空格表示换行），`.editorconfig` 写了的以它为准。
#[test]
fn save_defaults_fill_in_what_editorconfig_leaves_unset() {
    let dir = crate::test_util::scratch("tidy-defaults");
    let on = SaveDefaults {
        trim_trailing_whitespace: true,
        insert_final_newline: true,
    };
    let tidied = |name: &str, text: &str| {
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        let mut doc = crate::Document::open(crate::DocumentId(1), path).unwrap();
        doc.tidy_for_save(None, false, on);
        doc.text_range(0, 100).unwrap()
    };
    assert_eq!(tidied("a.py", "a = \nb"), "a =\nb\n");
    assert_eq!(tidied("a.md", "a  \nb"), "a  \nb\n");
    fs::write(
        dir.join(".editorconfig"),
        "root = true\n[*]\ntrim_trailing_whitespace = false\ninsert_final_newline = false\n",
    )
    .unwrap();
    assert_eq!(tidied("b.py", "a = \nb"), "a = \nb");
    fs::remove_dir_all(&dir).unwrap();
}
