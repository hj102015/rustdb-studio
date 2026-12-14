//! 调试日志：设置里打开后，把连接、SQL 与错误写入本机日志文件，便于排查兼容性问题。
//!
//! 默认关闭；日志写在配置目录下的 `debug.log`，时间戳为 UTC。

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// 日志超过这个大小后，下次开启时清空重来，避免无限增长。
const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// 单条日志里保留的字符上限，主要用来截断长 SQL。
const MAX_TEXT: usize = 4000;

static ENABLED: AtomicBool = AtomicBool::new(false);
static FILE: Mutex<Option<File>> = Mutex::new(None);

/// 日志文件路径。
pub fn path() -> PathBuf {
    crate::storage::config_dir().join("debug.log")
}

/// 日志是否已打开。热路径先看这个标记，关闭时几乎没有开销。
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// 切换开关。打开失败时返回原因，由界面提示。
pub fn set_enabled(on: bool) -> Result<(), String> {
    if on == enabled() {
        return Ok(());
    }
    if on {
        open()?;
        ENABLED.store(true, Ordering::Relaxed);
        log(format!(
            "===== 调试日志开始：RustDB Studio {} · {} {}（时间戳为 UTC）=====",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    } else {
        log("===== 调试日志关闭 =====");
        ENABLED.store(false, Ordering::Relaxed);
        if let Ok(mut slot) = FILE.lock() {
            *slot = None;
        }
    }
    Ok(())
}

/// 记录线程 panic。后台线程挂掉时界面只会一直「加载中…」，这里留下现场。
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(format!("线程异常：{info}"));
        previous(info);
    }));
}

/// 写一行日志；未开启时直接返回。
pub fn log(message: impl AsRef<str>) {
    if !enabled() {
        return;
    }
    let Ok(mut slot) = FILE.lock() else {
        return;
    };
    let Some(file) = slot.as_mut() else {
        return;
    };
    let _ = writeln!(file, "[{}] {}", timestamp(), message.as_ref());
    let _ = file.flush();
}

/// 多行 SQL 压成一行并截断，日志里更好读。
pub fn brief(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
        if out.len() >= MAX_TEXT {
            out.push('…');
            break;
        }
    }
    out
}

fn open() -> Result<(), String> {
    let path = path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("无法创建目录 {}：{e}", dir.display()))?;
    }
    if fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0) > MAX_BYTES {
        let _ = fs::remove_file(&path);
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("无法写入 {}：{e}", path.display()))?;
    if let Ok(mut slot) = FILE.lock() {
        *slot = Some(file);
    }
    Ok(())
}

/// `YYYY-MM-DD HH:MM:SS.mmm`，UTC。
fn timestamp() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = now.as_secs() as i64;
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let rest = seconds.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}.{:03}",
        rest / 3600,
        (rest % 3600) / 60,
        rest % 60,
        now.subsec_millis()
    )
}

/// 把 1970-01-01 起的天数换成公历年月日。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brief_collapses_whitespace() {
        assert_eq!(brief("SELECT\n  a,\n\tb FROM t"), "SELECT a, b FROM t");
    }

    #[test]
    fn timestamp_has_expected_shape() {
        let text = timestamp();
        assert_eq!(text.len(), 23);
        assert_eq!(&text[4..5], "-");
        assert_eq!(&text[10..11], " ");
    }
}
