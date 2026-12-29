//! 系统选择器授予的本机文件和目录。重复授权同一路径时只保留最新的 URI。

#![allow(clippy::disallowed_methods, reason = "文件选择器只接受本机授权路径")]

use super::Session;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize, Clone, Debug)]
pub(super) struct Grant {
    pub uri: String,
    pub path: PathBuf,
    pub persistent: bool,
}

impl Grant {
    pub fn checked(&self, folder: bool, creating: bool) -> Result<PathBuf, String> {
        let path = &self.path;
        if !path.is_absolute() || winc_backend::is_remote(path) || self.uri.is_empty() {
            return Err(winc_i18n::t!("ohos-choose-local").into());
        }
        #[cfg(target_env = "ohos")]
        if !self.uri.starts_with("file://docs/") || !path.starts_with("/storage") {
            return Err(winc_i18n::t!("ohos-choose-picker").into());
        }
        if creating && !path.exists() && !path.is_symlink() {
            let parent = path.parent().ok_or(winc_i18n::t!("ohos-invalid-path"))?;
            let base = winc_config::files::canonicalize(parent).map_err(|e| e.to_string())?;
            if base != parent {
                return Err(winc_i18n::t!("ohos-choose-no-links").into());
            }
            return Ok(path.clone());
        }
        let actual = winc_config::files::canonicalize(path)
            .map_err(|e| winc_i18n::t!("ohos-file-access", error = e.to_string()))?;
        if actual != *path || (folder && !actual.is_dir()) || (!folder && !actual.is_file()) {
            return Err(winc_i18n::t!("ohos-choose-regular").into());
        }
        Ok(actual)
    }
}

#[derive(Default)]
pub(super) struct Disk {
    pub grants: Vec<Grant>,
    pub directories: Vec<PathBuf>,
    pub pending_revoke: Vec<String>,
    // 用户未启用会话恢复，或系统未能重新激活。只保留用于手动撤销的 URI。
    pub inactive: Vec<String>,
}

impl Disk {
    pub fn register(&mut self, grant: Grant, directory: bool) {
        self.pending_revoke.retain(|uri| *uri != grant.uri);
        self.inactive.retain(|uri| *uri != grant.uri);
        self.grants
            .retain(|g| g.uri != grant.uri && g.path != grant.path);
        if directory && !self.directories.contains(&grant.path) {
            self.directories.push(grant.path.clone());
        }
        self.grants.push(grant);
    }

    pub fn permits(&self, path: &Path) -> bool {
        self.grants.iter().any(|grant| {
            grant.path == path
                || self.directories.contains(&grant.path) && path.starts_with(&grant.path)
        })
    }
}

impl Session {
    pub fn picked(&mut self, grant: Option<Grant>) -> Result<(), String> {
        let Some((dir, creating)) = self.picking.take() else {
            return Err(winc_i18n::t!("ohos-picker-closed").into());
        };
        let path = if let Some(grant) = grant {
            match grant.checked(dir, creating) {
                Ok(path) => {
                    self.desktop.authorize(&path, dir);
                    self.disk.register(grant, dir);
                    Some(path)
                }
                Err(error) => {
                    let _ = self.desktop.picked(None);
                    return Err(error);
                }
            }
        } else {
            None
        };
        self.desktop.picked(path).map_err(|e| e.to_string())
    }

    pub fn forget(&mut self) -> Result<(), String> {
        if self.picking.is_some() || !self.desktop.forget() {
            return Err(winc_i18n::t!("ohos-save-first").into());
        }
        // 先停止应用内访问。系统确认撤销前保留 URI，供下次启动重试。
        self.disk.directories.clear();
        self.disk.pending_revoke.append(&mut self.disk.inactive);
        self.disk.pending_revoke.extend(
            self.disk
                .grants
                .drain(..)
                .filter(|g| g.persistent)
                .map(|g| g.uri),
        );
        self.sync_revocations = true;
        self.checkpoint(true)
    }
}
