//! 远程连接中显式选择的密钥文件路径。

use super::State;

impl State {
    /// 返回用户为连接目标 `target` 指定的密钥文件；没有指定时返回 `None`。
    pub fn remote_key(&self, target: &str) -> Option<&str> {
        (self.remote_keys.iter())
            .find(|(known, _)| known == target)
            .map(|(_, key)| key.as_str())
    }

    /// 记下连接目标 `target` 使用的密钥文件 `key`；`key` 为空时去掉这条记录。
    pub fn set_remote_key(&mut self, target: &str, key: &str) {
        self.remote_keys.retain(|(known, _)| known != target);
        if !key.is_empty() {
            self.remote_keys.push((target.to_owned(), key.to_owned()));
            self.remote_keys.sort();
        }
    }

    /// 撤销本机文件授权时取出并清空显式指定的 SSH 密钥路径，包括尚未打开目录的主机。
    pub fn take_remote_keys(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.remote_keys)
    }
}
