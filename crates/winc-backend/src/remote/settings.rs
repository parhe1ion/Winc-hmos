//! 按目标保存 SSH 密钥路径和远端环境变量。

use crate::Target;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

#[derive(Clone)]
enum Identity {
    AsGiven(String),
    Authorized(std::path::PathBuf),
}

/// 各个目标登录时使用的密钥文件。
static IDENTITIES: Mutex<Option<HashMap<Target, Identity>>> = Mutex::new(None);

/// 登记连接 `target` 时使用的密钥文件 `key`（`ssh -i`）；`None` 或空的路径去掉登记，由用户的
/// `ssh` 配置和 agent 决定。此后为该目标构造的 `ssh` 命令都带上它。
///
/// 路径原样交给 `ssh`，其中开头的 `~` 由 `ssh` 展开；这里不读取文件。
pub fn set_identity(target: &Target, key: Option<&str>) {
    let key = key
        .filter(|key| !key.is_empty())
        .map(|key| Identity::AsGiven(key.to_owned()));
    register_identity(target, key);
}

/// 登记宿主已经核实授权的本机密钥。每次构造 SSH 命令时再次检查路径，避免沿用被替换的链接。
pub fn set_authorized_identity(target: &Target, path: Option<&Path>) {
    register_identity(target, path.map(|p| Identity::Authorized(p.to_path_buf())));
}

fn register_identity(target: &Target, key: Option<Identity>) {
    let mut keys = IDENTITIES.lock().unwrap_or_else(PoisonError::into_inner);
    let keys = keys.get_or_insert_default();
    match key {
        Some(key) => keys.insert(target.clone(), key),
        None => keys.remove(target),
    };
}

/// 返回为 `target` 登记的密钥文件。宿主授权的文件必须仍是原路径下的普通文件。
pub fn identity(target: &Target) -> Option<String> {
    let key = IDENTITIES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(target)?
        .clone();
    match key {
        Identity::AsGiven(key) => Some(key),
        Identity::Authorized(path) => {
            if !path.is_absolute() || crate::is_remote(&path) {
                return None;
            }
            #[allow(clippy::disallowed_methods, reason = "只核实宿主已授权的本机密钥文件")]
            let real = std::fs::canonicalize(&path).ok()?;
            if real != path || !crate::fs::is_file(&path) {
                return None;
            }
            path.into_os_string().into_string().ok()
        }
    }
}

/// 各个目标上用户设置的环境变量（变量名和值）。
type Envs = HashMap<Target, Vec<(String, String)>>;

/// 远端环境变量登记表：所有主机共享的默认变量，以及按主机覆盖的变量。
#[derive(Default)]
struct EnvRegistry {
    default: Vec<(String, String)>,
    hosts: Envs,
}

/// 远端环境变量，由 [`set_default_env`] 和 [`set_envs`] 登记。
static ENVS: Mutex<Option<EnvRegistry>> = Mutex::new(None);

/// [`env()`] 给出的 `PATH` 的值中代表那台主机上原有 `PATH` 的写法，由使用的一方展开。
pub const PATH_REFERENCE: &str = "$PATH";

/// 改为登记所有远端主机共享的默认环境变量（变量名和值），此前的默认登记全部去掉。
pub fn set_default_env(env: impl IntoIterator<Item = (String, String)>) {
    let mut guard = ENVS.lock().unwrap_or_else(PoisonError::into_inner);
    guard.get_or_insert_with(EnvRegistry::default).default = env.into_iter().collect();
}

/// 改为登记 `envs` 中各个目标的环境变量（变量名和值），此前的按主机登记全部去掉。
///
/// 这里只保存，不加到命令上：启动用户工具（语言服务器、格式化工具、`git`、终端）的一方取得
/// 它们（见 [`env()`]）再设置，本程序自己在远端运行的命令不受影响。
pub fn set_envs(envs: impl IntoIterator<Item = (Target, Vec<(String, String)>)>) {
    let envs: HashMap<_, _> = envs
        .into_iter()
        .filter(|(_, env)| !env.is_empty())
        .collect();
    let mut guard = ENVS.lock().unwrap_or_else(PoisonError::into_inner);
    guard.get_or_insert_with(EnvRegistry::default).hosts = envs;
}

/// 返回为 `target` 生效的环境变量（全局默认与单主机覆盖合并，同名以单主机为准），没有登记时为空。
/// 值原样返回，`PATH` 中的 [`PATH_REFERENCE`] 没有展开。
pub fn env(target: &Target) -> Vec<(String, String)> {
    let guard = ENVS.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(reg) = guard.as_ref() else {
        return Vec::new();
    };
    let mut out = reg.default.clone();
    if let Some(host) = reg.hosts.get(target) {
        for (key, value) in host {
            if let Some(existing) = out.iter_mut().find(|(k, _)| k == key) {
                existing.1.clone_from(value);
            } else {
                out.push((key.clone(), value.clone()));
            }
        }
    }
    out
}
