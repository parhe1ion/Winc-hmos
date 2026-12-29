//! 在同一台主机上固定字体和工作区，逐像素比较桌面窗口与嵌入窗口的 CPUI 输出。

use super::*;
use crate::app::embedded::Embedded;

#[test]
fn embedded_workspace_and_find_match_desktop_pixels() {
    let dir = sample_folder("embedded-pixels");
    let mut config = Config {
        ui_animations: Some(false),
        cursor_blinking: Some(false),
        ..Config::default()
    };
    App::limit_embedded_services(&mut config);
    let mut desktop = App::for_test(Editor::default(), config.clone());
    desktop.window.focused = true;
    let mut host = Embedded::new(config, None, FontSet::default()).unwrap();
    desktop.editor.open_folder(&dir).unwrap();
    host.authorize(&dir, true);
    host.editor_mut()
        .open_authorized_folder(&dir, false)
        .unwrap();
    for editor in [&mut desktop.editor, host.editor_mut()] {
        editor.open(&dir.join("Cargo.toml"));
        editor.open(&dir.join("short.rs"));
        editor
            .active_mut()
            .unwrap()
            .set_primary(Selection::new(3, 7));
    }
    for find in [false, true] {
        if find {
            desktop.open_search(false);
            host.key("f", true, false, false, true);
            host.key("f", false, false, false, false);
            assert_eq!(host.ime_context().text, "main");
        }
        for scale in [1.0, 1.25, 1.9] {
            desktop.frame.renderer = Some(offscreen(&desktop, SIZE, scale));
            desktop.sync_zoom();
            desktop.relayout();
            desktop.redraw();
            assert_eq!(desktop.hits.tabs.len(), 2);
            assert!(desktop.layout.tree.h > 0.0 && desktop.layout.status.h > 0.0);
            assert_eq!(desktop.bars.find.open, find);
            let frame = desktop.frame.renderer.as_ref().unwrap().snapshot().unwrap();
            let pixels = host.draw(frame.width, frame.height, scale).unwrap();
            assert_eq!(pixels.len(), frame.pixels.len());
            let changed = pixels
                .iter()
                .zip(&frame.pixels)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(changed, 0, "缩放 {scale}，查找条 {find}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
