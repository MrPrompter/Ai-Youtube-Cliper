use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};
use chrono::Local;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

pub const CMD_LOG_RING_CAPACITY: usize = 1500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CmdLogLinePayload {
    pub timestamp: String,
    pub source: String,
    pub stream: String,
    pub line: String,
}

fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for ch in chars.by_ref() {
                    if ('@'..='~').contains(&ch) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LogLevel {
    Info,
    Warning,
    Error,
    Crash,
    Debug,
}

impl LogLevel {
    pub fn label(&self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Warning => "WARN",
            LogLevel::Error => "ERROR",
            LogLevel::Crash => "CRASH",
            LogLevel::Debug => "DEBUG",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: LogLevel,
    pub message: String,
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_key: Option<String>,
}

pub struct AppLogger {
    entries: Arc<Mutex<Vec<LogEntry>>>,
    cmd_lines: Arc<Mutex<VecDeque<CmdLogLinePayload>>>,
    app_handle: Mutex<Option<AppHandle>>,
}

static LOGGER_INSTANCE: OnceLock<AppLogger> = OnceLock::new();

pub fn format_readable_timestamp() -> String {
    let formatted = Local::now().format("%I:%M %p").to_string();
    formatted.strip_prefix('0').unwrap_or(&formatted).to_string()
}

pub fn format_cmd_timestamp() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

impl AppLogger {
    pub fn global() -> &'static AppLogger {
        LOGGER_INSTANCE.get_or_init(|| AppLogger {
            entries: Arc::new(Mutex::new(Vec::new())),
            cmd_lines: Arc::new(Mutex::new(VecDeque::with_capacity(CMD_LOG_RING_CAPACITY))),
            app_handle: Mutex::new(None),
        })
    }

    pub fn set_app_handle(&self, handle: AppHandle) {
        if let Ok(mut guard) = self.app_handle.lock() {
            *guard = Some(handle);
        }
    }

    pub fn push_cmd_line(&self, source: &str, stream: &str, line: impl Into<String>) {
        let clean = strip_ansi_codes(&line.into());
        let trimmed = clean.trim_end_matches(&['\r', '\n'][..]).trim();
        if trimmed.is_empty() {
            return;
        }

        let payload = CmdLogLinePayload {
            timestamp: format_cmd_timestamp(),
            source: source.to_string(),
            stream: stream.to_string(),
            line: trimmed.to_string(),
        };

        if let Ok(mut buf) = self.cmd_lines.lock() {
            if let Some(last) = buf.back() {
                if last.source == payload.source && last.line == payload.line {
                    return;
                }
            }
            while buf.len() >= CMD_LOG_RING_CAPACITY {
                buf.pop_front();
            }
            buf.push_back(payload.clone());
        }

        if let Ok(guard) = self.app_handle.lock() {
            if let Some(app) = guard.as_ref() {
                let _ = app.emit("cmd-log-line", payload);
            }
        }
    }

    pub fn emit_cmd_line(source: &str, stream: &str, line: impl Into<String>) {
        Self::global().push_cmd_line(source, stream, line);
    }

    pub fn get_cmd_lines(&self) -> Vec<CmdLogLinePayload> {
        self.cmd_lines
            .lock()
            .map(|b| b.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn log(&self, level: LogLevel, message: impl Into<String>, details: Option<String>) {
        self.log_keyed(level, message, details, None);
    }

    pub fn log_keyed(
        &self,
        level: LogLevel,
        message: impl Into<String>,
        details: Option<String>,
        event_key: Option<String>,
    ) {
        let timestamp = format_readable_timestamp();
        let msg = message.into();

        let mut deduplicated = false;
        if let Ok(mut lock) = self.entries.lock() {
            // Deduplicate consecutive identical entries or repeated entries with same event_key / recent message
            if let Some(last) = lock.last_mut() {
                if last.level == level && last.message == msg {
                    last.timestamp = timestamp.clone();
                    if details.is_some() {
                        last.details = details.clone();
                    }
                    deduplicated = true;
                }
            }

            if !deduplicated {
                if let Some(ref key) = event_key {
                    if let Some(existing) = lock
                        .iter_mut()
                        .rev()
                        .take(30)
                        .find(|e| e.event_key.as_deref() == Some(key.as_str()) && e.message == msg)
                    {
                        existing.timestamp = timestamp.clone();
                        if details.is_some() {
                            existing.details = details.clone();
                        }
                        deduplicated = true;
                    }
                } else if matches!(level, LogLevel::Info | LogLevel::Warning | LogLevel::Debug) {
                    if let Some(existing) = lock
                        .iter_mut()
                        .rev()
                        .take(12)
                        .find(|e| e.level == level && e.message == msg)
                    {
                        existing.timestamp = timestamp.clone();
                        deduplicated = true;
                    }
                }
            }

            if !deduplicated {
                if lock.len() >= 1000 {
                    lock.remove(0);
                }
                lock.push(LogEntry {
                    timestamp,
                    level,
                    message: msg.clone(),
                    details,
                    event_key,
                });
            }
        }

        if !deduplicated {
            let stream = match level {
                LogLevel::Warning => "warn",
                LogLevel::Error | LogLevel::Crash => "error",
                _ => "info",
            };
            self.push_cmd_line("APP", stream, msg);
        }
    }

    pub fn info(message: impl Into<String>) {
        Self::global().log(LogLevel::Info, message, None);
    }

    pub fn info_keyed(key: impl Into<String>, message: impl Into<String>) {
        Self::global().log_keyed(LogLevel::Info, message, None, Some(key.into()));
    }

    pub fn warn(message: impl Into<String>) {
        Self::global().log(LogLevel::Warning, message, None);
    }

    pub fn warn_keyed(key: impl Into<String>, message: impl Into<String>) {
        Self::global().log_keyed(LogLevel::Warning, message, None, Some(key.into()));
    }

    pub fn error(message: impl Into<String>, details: Option<String>) {
        Self::global().log(LogLevel::Error, message, details);
    }

    pub fn crash(message: impl Into<String>, details: Option<String>) {
        Self::global().log(LogLevel::Crash, message, details);
    }

    #[allow(dead_code)]
    pub fn debug(message: impl Into<String>, details: Option<String>) {
        Self::global().log(LogLevel::Debug, message, details);
    }

    pub fn get_entries(&self) -> Vec<LogEntry> {
        self.entries.lock().map(|l| l.clone()).unwrap_or_default()
    }

    pub fn error_count(&self) -> usize {
        self.entries
            .lock()
            .map(|l| {
                l.iter()
                    .filter(|e| e.level == LogLevel::Error || e.level == LogLevel::Crash)
                    .count()
            })
            .unwrap_or(0)
    }

    pub fn clear(&self) {
        if let Ok(mut lock) = self.entries.lock() {
            lock.clear();
        }
        if let Ok(mut cmd_lock) = self.cmd_lines.lock() {
            cmd_lock.clear();
        }
    }

    pub fn export_text(&self) -> String {
        let entries = self.get_entries();
        let mut out = String::new();
        for e in entries {
            out.push_str(&format!("[{}] [{}] {}\n", e.timestamp, e.level.label(), e.message));
            if let Some(d) = &e.details {
                out.push_str(&format!("    Details: {}\n", d));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_log_deduplication_and_timestamp() {
        let logger = AppLogger {
            entries: Arc::new(Mutex::new(Vec::new())),
            cmd_lines: Arc::new(Mutex::new(VecDeque::new())),
            app_handle: Mutex::new(None),
        };
        logger.log_keyed(LogLevel::Info, "Initialized studio", None, Some("init".into()));
        logger.log_keyed(LogLevel::Info, "Initialized studio", None, Some("init".into()));
        logger.log(LogLevel::Info, "Stage finished", None);
        logger.log_keyed(LogLevel::Info, "Initialized studio", None, Some("init".into()));

        let entries = logger.get_entries();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].timestamp.ends_with("AM") || entries[0].timestamp.ends_with("PM"));
    }

    #[test]
    fn test_cmd_log_ring_buffer_caps_at_1500() {
        let logger = AppLogger {
            entries: Arc::new(Mutex::new(Vec::new())),
            cmd_lines: Arc::new(Mutex::new(VecDeque::with_capacity(CMD_LOG_RING_CAPACITY))),
            app_handle: Mutex::new(None),
        };
        for i in 0..1600 {
            logger.push_cmd_line("YT-DLP", "stdout", format!("line {}", i));
        }
        let lines = logger.get_cmd_lines();
        assert_eq!(lines.len(), 1500);
        assert_eq!(lines.first().unwrap().line, "line 100");
        assert_eq!(lines.last().unwrap().line, "line 1599");
    }
}
