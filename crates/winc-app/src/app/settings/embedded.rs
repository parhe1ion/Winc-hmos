//! 嵌入窗口使用宿主提供的系统服务。暂未接入的模块在首次启动和重新读取配置时保持关闭。

use super::*;

impl App {
    /// 在启动模块或比较配置差异之前应用宿主限制，保留编辑和内置格式化选项。
    pub(crate) fn limit_embedded_services(config: &mut Config) {
        // 新装时可直接克隆、连接和使用终端，用户在模块设置中关闭后保持关闭。
        config.git_enabled.get_or_insert(true);
        config.remote_enabled.get_or_insert(true);
        config.terminal_enabled.get_or_insert(true);
        // UIAbility 没有可由 Git 调用的 winc --wait 命令，保留 Shell 自己的编辑器。
        config.terminal_git_editor = Some(false);
        config.plugins_enabled = Some(false);
        config.debug_enabled = Some(false);
        config.telemetry_enabled = Some(false);
        config.update_auto_check = Some(false);
        config.open_files_in_new_window = Some(false);
        config.ui_native_title_bar = Some(true);
        config.markdown_remote_images = Some(false);
    }

    /// 开关还会直接启动服务，须在修改配置前检查。独立桌面窗口继续使用完整设置。
    pub(super) fn reject_embedded_setting(&mut self, setting: Setting) -> bool {
        if !self.is_embedded()
            || !matches!(
                setting,
                Setting::TerminalGitEditor
                    | Setting::PluginsModule
                    | Setting::DebugEnabled
                    | Setting::Telemetry
                    | Setting::CheckUpdates
                    | Setting::OpenFilesInNewWindow
                    | Setting::SystemTitleBar
                    | Setting::RemoteImages
            )
        {
            return false;
        }
        let message = t!("common-action-unavailable", action = setting.label());
        self.show_settings_error(&message);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn embedded_app() -> App {
        let mut config = Config::default();
        App::limit_embedded_services(&mut config);
        let mut app = App::for_test(Editor::default(), config);
        app.host = Some(Default::default());
        app
    }

    #[test]
    fn embedded_window_follows_the_desktop_keymap_and_search_style() {
        use winc_config::SearchStyle;
        let mut app = embedded_app();
        assert_eq!(app.config.keymap, Config::default().keymap);
        assert_eq!(app.search_style(), SearchStyle::Dialog);
        app.config.keymap = Some("vscode".into());
        App::limit_embedded_services(&mut app.config);
        assert_eq!(app.search_style(), SearchStyle::Sidebar);
        app.config.find_in_files = Some(SearchStyle::Dialog);
        assert_eq!(app.search_style(), SearchStyle::Dialog);
    }

    #[test]
    fn new_settings_keep_host_limits_and_local_editor_preferences() {
        let mut app = embedded_app();
        app.adopt_config(Config {
            terminal_enabled: Some(true),
            terminal_git_editor: Some(true),
            git_enabled: Some(true),
            remote_enabled: Some(true),
            lsp_enabled: None,
            plugins_enabled: Some(true),
            debug_enabled: Some(true),
            telemetry_enabled: Some(true),
            update_auto_check: Some(true),
            open_files_in_new_window: Some(true),
            ui_native_title_bar: Some(false),
            markdown_remote_images: Some(true),
            format_on_save: Some(true),
            theme: Some(ThemeChoice::Light),
            ..Config::default()
        });
        for setting in [
            Setting::TerminalGitEditor,
            Setting::PluginsModule,
            Setting::Telemetry,
            Setting::CheckUpdates,
            Setting::OpenFilesInNewWindow,
            Setting::RemoteImages,
        ] {
            assert!(!app.switch_on(setting), "{setting:?}");
        }
        assert_eq!(app.tool_mode(Setting::LspEnabled), None);
        assert_eq!(app.tool_mode(Setting::DebugEnabled), Some(false));
        assert!(app.terminal_enabled() && app.git_enabled() && app.remote_enabled());
        app.settings_toggle(Setting::TerminalGitEditor);
        assert!(!app.switch_on(Setting::TerminalGitEditor));
        assert!(app.switch_on(Setting::SystemTitleBar));
        assert!(app.switch_on(Setting::FormatOnSave));
        assert!(!app.palette.dark);
    }

    #[test]
    fn language_servers_can_be_configured_without_plugins_and_survive_reload() {
        let mut app = embedded_app();
        assert!(!app.lsp_enabled());
        assert!(!app.reject_embedded_setting(Setting::LspEnabled));
        assert!(app.settings_modules().lsp);
        app.reset_lsp_settings();
        assert!(app.settings.listed.lsp.contains(&("typescript", 0)));
        let command = "typescript-language-server --stdio";
        app.settings_commit_lsp("typescript", 0, Some(command.into()));
        assert!(app.lsp_enabled());
        assert!(!app.plugins_wanted());
        assert!(!app.official_pending_language("typescript"));
        assert!(app.missing_language_plugin("rust").is_none());
        let configured = app.config.clone();
        app.set_tool_mode(Setting::LspEnabled, Some(false));
        app.adopt_config(app.config.clone());
        assert!(!app.lsp_enabled());
        assert!(!app.settings_modules().lsp);
        app.adopt_config(configured);
        assert!(app.lsp_enabled());
        assert_eq!(app.lsp_commands_for("typescript").unwrap()[0].line, command);
        app.set_tool_mode(Setting::LspEnabled, Some(true));
        assert_eq!(app.tool_mode(Setting::LspEnabled), Some(true));
        assert!(!app.plugins_enabled());
        assert_eq!(app.tool_mode(Setting::DebugEnabled), Some(false));
    }

    #[test]
    fn server_settings_open_only_the_private_config_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let config = root.join("config.json");
        let session = root.join("session.json");
        std::fs::write(&config, "{}").unwrap();
        std::fs::write(&session, "{}").unwrap();
        let mut app = embedded_app();
        app.editor = Editor::for_authorized_files();
        app.store.config_path = Some(config.clone());
        assert!(!app.host.as_ref().unwrap().permits(&config, false));
        app.open_lsp_server_settings("emmylua_ls".into());
        assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&config));
        let host = app.host.as_ref().unwrap();
        assert!(host.permits(&config, false));
        assert!(!host.permits(&session, false));
        assert!(!host.permits_folder(&root));
        assert!(app.tree_path_check()(&config).is_err());
    }

    #[test]
    fn embedded_title_bar_stays_under_host_control() {
        let mut app = embedded_app();
        assert!(app.switch_on(Setting::SystemTitleBar));
        app.settings_toggle(Setting::SystemTitleBar);
        assert!(app.switch_on(Setting::SystemTitleBar));
        assert!(!app.window.controls);
        assert!(app.overlays.alert.is_some());
    }

    #[test]
    fn embedded_tools_follow_module_settings_across_reload() {
        let mut app = embedded_app();
        assert!(app.git_enabled() && app.remote_enabled() && app.terminal_enabled());
        app.adopt_config(Config {
            git_enabled: Some(false),
            remote_enabled: Some(false),
            terminal_enabled: Some(false),
            ..Default::default()
        });
        assert!(!app.git_enabled() && !app.remote_enabled() && !app.terminal_enabled());
        for setting in [
            Setting::GitModule,
            Setting::RemoteModule,
            Setting::TerminalModule,
        ] {
            assert!(!app.reject_embedded_setting(setting));
        }
    }

    #[test]
    fn automatic_theme_uses_the_last_host_appearance() {
        let mut app = embedded_app();
        app.host.as_mut().unwrap().system_theme = Some(Theme::Light);
        app.apply_theme(ThemeChoice::Dark);
        assert!(app.palette.dark);
        assert_eq!(app.system_theme(), Some(Theme::Light));
        app.apply_theme(ThemeChoice::Auto);
        assert!(!app.palette.dark);
    }
}
