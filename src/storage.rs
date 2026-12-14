//! 连接配置、SQL 库与会话的本地持久化。

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{
    ConnGroup, ConnectionConfig, DbKind, HistoryEntry, NodeKey, SessionTab, SqlFolder, SqlSnippet,
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub connections: Vec<ConnectionConfig>,
    #[serde(default)]
    pub groups: Vec<ConnGroup>,
    /// SQL 库的文件夹。
    #[serde(default)]
    pub sql_folders: Vec<SqlFolder>,
    /// SQL 库的片段。
    #[serde(default)]
    pub sql_snippets: Vec<SqlSnippet>,
    /// 记录调试日志到配置目录下的 `debug.log`，默认关闭。
    #[serde(default)]
    pub debug_log: bool,
    /// 上次退出时的界面状态。
    #[serde(default)]
    pub session: Session,
}

/// 重启后恢复的界面状态。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub tabs: Vec<SessionTab>,
    #[serde(default)]
    pub active: Option<u64>,
    #[serde(default)]
    pub expanded: Vec<NodeKey>,
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
    /// `Some(true)` 深色，`Some(false)` 浅色，`None` 跟随系统。
    #[serde(default)]
    pub dark: Option<bool>,
    #[serde(default)]
    pub show_inspector: Option<bool>,
}

/// 配置文件所在目录，三平台通用。
pub fn config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("RustDB Studio");
        }
    }
    #[cfg(target_vendor = "apple")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join("Library/Application Support/RustDB Studio");
        }
    }
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(config).join("rustdb-studio");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config/rustdb-studio");
    }
    PathBuf::from(".rustdb-studio")
}

pub fn config_path() -> PathBuf {
    config_dir().join("connections.json")
}

pub fn load() -> Settings {
    let path = config_path();
    let Ok(text) = fs::read_to_string(&path) else {
        return Settings::default();
    };
    if let Ok(settings) = serde_json::from_str(&text) {
        return settings;
    }
    // 配置里可能有已经下线的数据库类型，先剔掉这些连接再读，避免整份配置被丢弃。
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Settings::default();
    };
    if let Some(list) = value.get_mut("connections").and_then(|v| v.as_array_mut()) {
        list.retain(|item| {
            item.get("kind")
                .is_some_and(|kind| serde_json::from_value::<DbKind>(kind.clone()).is_ok())
        });
    }
    serde_json::from_value(value).unwrap_or_default()
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建配置目录 {}: {e}", dir.display()))?;
    let path = config_path();
    let mut settings = settings.clone();
    for connection in &mut settings.connections {
        if !connection.save_password || connection.keyring {
            connection.password.clear();
        }
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("无法写入 {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

// ---------------------------------------------------------------- 系统密钥环

const KEYRING_SERVICE: &str = "rustdb-studio";

fn keyring_user(id: u64) -> String {
    format!("connection-{id}")
}

/// 把密码写进系统密钥环，返回是否成功。不可用时由调用方退回明文保存。
pub fn keyring_store(id: u64, password: &str) -> bool {
    if password.is_empty() {
        return false;
    }
    keyring::Entry::new(KEYRING_SERVICE, &keyring_user(id))
        .and_then(|entry| entry.set_password(password))
        .is_ok()
}

/// 从系统密钥环读取密码。
pub fn keyring_load(id: u64) -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, &keyring_user(id))
        .ok()
        .and_then(|entry| entry.get_password().ok())
        .filter(|password| !password.is_empty())
}

/// 删除连接对应的密钥环条目。
pub fn keyring_delete(id: u64) {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, &keyring_user(id)) {
        let _ = entry.delete_credential();
    }
}
