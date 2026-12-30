//! SSH 连接对话框、密钥授权和重连时的表单恢复。

use super::*;

impl App {
    /// 打开连接远端主机的对话框，填好主机 `host` 和端口 `port`（可以为空）；`start` 为真且
    /// 填写的内容有效时立即开始连接。
    ///
    /// 连接期间对话框一直在：按钮显示「正在连接…」，失败的原因写在对话框里，改了再连；成功
    /// 后进入选择目录的面板。取消回到主机面板。
    pub(in crate::app) fn open_connect_dialog(&mut self, host: &str, port: &str, start: bool) {
        self.remote.form = Some((host.to_owned(), port.to_owned()));
        // 已有的对话框（例如上一次的）由这一个替换，不算用户取消。
        if matches!(
            self.overlays.form_dialog.as_ref().map(|d| &d.kind),
            Some(FormKind::Connect)
        ) {
            self.remote.stepping = true;
            self.close_form_dialog();
        }
        let mut name = TextField::default();
        name.insert(host);
        self.show_form_dialog(FormKind::Connect, name, DialogPart::Branch);
        // 为这台主机指定过的密钥文件。
        let key = parse_port(port)
            .ok()
            .and_then(|port| Target::with_port(host, port))
            .and_then(|target| self.state.remote_key(target.as_str()))
            .unwrap_or_default()
            .to_owned();
        if let Some(dialog) = &mut self.overlays.form_dialog {
            dialog.second = TextField::with_filter(|c| c.is_ascii_digit());
            dialog.second.insert(port);
            dialog.third.insert(&key);
        }
        if start {
            self.submit_form_dialog();
        }
    }

    /// 重连及列出远程容器时同样要核实显式密钥的授权。没有密钥时沿用用户的 SSH 配置。
    pub(in crate::app) fn register_ssh_identity(&self, target: &Target) {
        let key = self.state.remote_key(target.as_str());
        #[cfg(feature = "embedded")]
        if let Some(host) = &self.host {
            let path = key.and_then(|key| host.authorized_ssh_key(key));
            remote::set_authorized_identity(target, path.as_deref());
            return;
        }
        remote::set_identity(target, key);
    }

    /// 显式指定的密钥在提交表单时须有效。留空时由 SSH 选择登录方式。
    fn ssh_key_problem(&self, key: &str) -> Option<&'static str> {
        if key.is_empty() {
            return None;
        }
        #[cfg(feature = "embedded")]
        if let Some(host) = &self.host {
            return host
                .authorized_ssh_key(key)
                .is_none()
                .then(|| t!("workspace-file-authorization"));
        }
        (!key_exists(key)).then(|| t!("workspace-remote-dialog-missing-key"))
    }

    /// 连接对话框按当前填写的内容能不能连接，以及主按钮上的字。
    pub(in crate::app) fn connect_plan(&self, dialog: &FormDialog) -> FormPlan {
        let (host, port) = (dialog.name.text().trim(), dialog.second.text().trim());
        let key = dialog.third.text().trim();
        let (problem, problem_in) = if !host.is_empty() && Target::with_port(host, None).is_none() {
            (Some(t!("workspace-remote-dialog-invalid-host")), None)
        } else if parse_port(port).is_err() {
            (
                Some(t!("workspace-remote-dialog-invalid-port")),
                Some(DialogPart::Second),
            )
        } else if let Some(problem) = self.ssh_key_problem(key) {
            // `ssh` 对不存在的密钥文件只是跳过，随后的失败看不出原因：在这里先说明。
            (Some(problem), Some(DialogPart::Third))
        } else {
            (None, None)
        };
        FormPlan {
            enabled: !host.is_empty() && problem.is_none(),
            problem: problem.map(str::to_owned),
            problem_in,
            confirm: match (dialog.running, self.remote_stage()) {
                (None, _) => t!("workspace-remote-dialog-connect"),
                (Some(_), None) => t!("workspace-remote-dialog-connecting"),
                (Some(_), Some(Stage::Fetching)) => t!("workspace-remote-dialog-preparing"),
                (Some(_), Some(Stage::Uploading)) => t!("workspace-remote-dialog-installing"),
                (Some(_), Some(Stage::Starting)) => t!("workspace-remote-dialog-starting"),
            },
            base: String::new(),
            base_enabled: false,
            dir: None,
        }
    }

    /// 提交连接对话框：开始连接，对话框留着显示进度。
    pub(in crate::app) fn submit_connect(&mut self) {
        let Some(dialog) = &mut self.overlays.form_dialog else {
            return;
        };
        let (host, port, key) = (
            dialog.name.text().trim().to_owned(),
            dialog.second.text().trim().to_owned(),
            dialog.third.text().trim().to_owned(),
        );
        let Some(target) = parse_port(&port)
            .ok()
            .and_then(|port| Target::with_port(&host, port))
        else {
            return;
        };
        // 同时只进行一次连接：没有开始的连接不显示为「正在连接」。
        if let Some(busy) = &self.remote.connecting {
            let message = t!("workspace-remote-connecting", host = busy.display_name());
            dialog.error = Some(message);
            self.request_redraw();
            return;
        }
        dialog.running = Some(CONNECTING);
        dialog.error = None;
        // 密钥文件按主机记下：此后经最近的目录、重新连接和终端登录这台主机时都用它。
        if self.state.remote_key(target.as_str()).unwrap_or_default() != key {
            let host = target.clone();
            self.update_state(move |state| state.set_remote_key(host.as_str(), &key));
        }
        self.remote.form = Some((host, port));
        self.remote_open(target, String::new(), self.remote.dialog_after);
        self.request_redraw();
    }

    /// 在编辑器中打开用户的 `ssh` 配置文件，没有时先建一个空的：主机的别名、密钥、跳板机等
    /// 都在其中设置，对本程序和终端里的 `ssh` 同样生效。
    pub(in crate::app) fn open_ssh_config(&mut self) {
        let Some(path) = ssh_config() else {
            return;
        };
        #[cfg(feature = "embedded")]
        if let Some(host) = &self.host
            && !host.permits(&path, true)
        {
            self.pick(crate::app::Pick::Open);
            return;
        }
        match ensure_config(&path) {
            Ok(()) => self.open_path(&path),
            Err(error) => self.notify(
                NoticeKind::Error,
                t!("workspace-remote-config-failed", error = error.to_string()),
            ),
        }
    }

    /// 在系统的面板中选好了密钥文件：填进连接对话框的密钥一行，焦点移到那里。
    pub(in crate::app) fn key_file_picked(&mut self, path: &Path) {
        let text = key_text(path, home_dir().as_deref());
        let dialog =
            (self.overlays.form_dialog.as_mut()).filter(|d| matches!(d.kind, FormKind::Connect));
        if let Some(dialog) = dialog {
            dialog.third.set_text("");
            dialog.third.insert(&text);
            dialog.focus = DialogPart::Third;
            dialog.error = None;
        }
        self.request_redraw();
    }

    /// 连接对话框即将被程序关闭（进入下一步、让位给询问）：这次关闭不算用户取消。
    pub(in crate::app) fn connect_dialog_steps_aside(&mut self) {
        let shown = self
            .overlays
            .form_dialog
            .as_ref()
            .map(|dialog| &dialog.kind);
        self.remote.stepping = matches!(shown, Some(FormKind::Connect));
    }

    /// 连接对话框关闭时调用。用户取消（关闭按钮、`Esc`、「取消」）时中止它的主机正在进行的连接，
    /// 回到主机面板。程序自己关闭时不做任何事。
    pub(in crate::app) fn connect_dialog_closed(&mut self) {
        if std::mem::take(&mut self.remote.stepping) {
            return;
        }
        if self.dialog_connecting() {
            self.cancel_remote();
        }
        self.remote.form = None;
        match self.remote.dialog_after {
            After::Terminal => self.open_terminal_host_picker(),
            _ => self.open_remote_picker(),
        }
    }

    /// 询问答复之后回到连接对话框：它的主机仍在连接时按「正在连接」显示。
    pub(in crate::app) fn restore_connect_dialog(&mut self) {
        let Some((host, port)) = self.remote.form.clone() else {
            return;
        };
        if self.remote.connecting.is_none() {
            return;
        }
        let running = self.dialog_connecting().then_some(CONNECTING);
        self.open_connect_dialog(&host, &port, false);
        if let Some(dialog) = &mut self.overlays.form_dialog {
            dialog.running = running;
        }
        self.turn_card(Card::Dialog);
    }
}
