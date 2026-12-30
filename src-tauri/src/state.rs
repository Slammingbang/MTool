use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

#[derive(Clone)]
pub struct AppPaths {
    pub root: PathBuf,
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
}

pub struct AppState {
    paths: Mutex<AppPaths>,
    pub config: Mutex<Value>,
}

pub fn default_root() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("MTool")
    } else {
        PathBuf::from(".").join("MTool")
    }
}

fn location_file() -> PathBuf {
    default_root().join("location.json")
}

fn read_location_root() -> Option<PathBuf> {
    let text = fs::read_to_string(location_file()).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let path = value.get("dataDir")?.as_str()?.trim();
    if path.is_empty() {
        return None;
    }
    let root = PathBuf::from(path);
    root.is_dir().then_some(root)
}

pub fn build_paths(root: PathBuf) -> AppPaths {
    AppPaths {
        config_path: root.join("config.json"),
        data_dir: root.join("data"),
        log_dir: root.join("logs"),
        root,
    }
}

pub fn default_config() -> Value {
    json!({
        "ui": {
            "theme": "system",
            "lastModule": "print",
            "closeToTray": true,
            "sidebarCollapsed": false,
            "logRetentionDays": 7
        },
        "modules": {
            "print": {
                "lastDir": "",
                "printer": "",
                "copies": 1,
                "duplex": "simplex",
                "amountOverrides": {}
            },
            "convert": {
                "lastDir": "",
                "lastOperation": "office2pdf",
                "imageFormat": "png",
                "dpi": 300,
                "overwrite": false,
                "customDir": false
            }
        }
    })
}

pub fn merge_values(base: &mut Value, overlay: &Value) {
    if let (Some(base_map), Some(overlay_map)) = (base.as_object_mut(), overlay.as_object()) {
        for (key, value) in overlay_map {
            if value.is_object() && base_map.get(key).map(Value::is_object).unwrap_or(false) {
                if let Some(target) = base_map.get_mut(key) {
                    merge_values(target, value);
                }
            } else {
                base_map.insert(key.clone(), value.clone());
            }
        }
    }
}

fn load_config(path: &Path) -> Value {
    let mut config = default_config();
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
            merge_values(&mut config, &parsed);
        }
    }
    config
}

pub fn save_config_atomic(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("创建配置目录失败：{error}"))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|error| format!("序列化配置失败：{error}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|error| format!("写入临时配置失败：{error}"))?;
    fs::rename(&tmp, path).map_err(|error| format!("替换配置失败：{error}"))?;
    Ok(())
}

fn same_path(a: &Path, b: &Path) -> bool {
    let a = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let b = fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

fn copy_dir_missing(source: &Path, target: &Path) -> Result<(), String> {
    if !source.exists() {
        return Ok(());
    }
    fs::create_dir_all(target).map_err(|error| format!("创建目录失败：{error}"))?;
    let entries = fs::read_dir(source).map_err(|error| format!("读取目录失败：{error}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let destination = target.join(entry.file_name());
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            copy_dir_missing(&path, &destination)?;
        } else if file_type.is_file() && !destination.exists() {
            fs::copy(&path, &destination)
                .map_err(|error| format!("复制文件失败：{error}"))?;
        }
    }
    Ok(())
}

impl AppState {
    pub fn new() -> Self {
        let root = read_location_root().unwrap_or_else(default_root);
        let paths = build_paths(root);
        let _ = fs::create_dir_all(&paths.data_dir);
        let _ = fs::create_dir_all(&paths.log_dir);
        let config = load_config(&paths.config_path);
        Self {
            paths: Mutex::new(paths),
            config: Mutex::new(config),
        }
    }

    pub fn paths(&self) -> AppPaths {
        self.paths
            .lock()
            .map(|paths| paths.clone())
            .unwrap_or_else(|_| build_paths(default_root()))
    }

    fn set_paths(&self, paths: AppPaths) {
        if let Ok(mut current) = self.paths.lock() {
            *current = paths;
        }
    }

    pub fn change_data_dir(&self, requested: &str) -> Result<AppPaths, String> {
        let trimmed = requested.trim();
        if trimmed.is_empty() {
            return Err("数据目录不能为空".to_string());
        }
        let requested_root = PathBuf::from(trimmed);
        if !requested_root.is_absolute() {
            return Err("请选择绝对路径".to_string());
        }
        fs::create_dir_all(&requested_root).map_err(|error| format!("创建数据目录失败：{error}"))?;

        let old_paths = self.paths();
        if same_path(&old_paths.root, &requested_root) {
            return Ok(old_paths);
        }

        let new_paths = build_paths(requested_root.clone());
        fs::create_dir_all(&new_paths.data_dir).map_err(|error| format!("创建模块数据目录失败：{error}"))?;
        fs::create_dir_all(&new_paths.log_dir).map_err(|error| format!("创建日志目录失败：{error}"))?;

        let config = self
            .config
            .lock()
            .map(|config| config.clone())
            .map_err(|_| "读取配置失败".to_string())?;
        save_config_atomic(&new_paths.config_path, &config)?;
        copy_dir_missing(&old_paths.data_dir, &new_paths.data_dir)?;
        copy_dir_missing(&old_paths.log_dir, &new_paths.log_dir)?;

        if same_path(&default_root(), &requested_root) {
            let _ = fs::remove_file(location_file());
        } else {
            let pointer = json!({ "dataDir": new_paths.root.to_string_lossy() });
            if let Some(parent) = location_file().parent() {
                fs::create_dir_all(parent).map_err(|error| format!("创建配置目录失败：{error}"))?;
            }
            fs::write(
                location_file(),
                serde_json::to_string_pretty(&pointer)
                    .map_err(|error| format!("序列化数据目录配置失败：{error}"))?,
            )
            .map_err(|error| format!("保存数据目录配置失败：{error}"))?;
        }

        self.set_paths(new_paths.clone());
        Ok(new_paths)
    }

    pub fn close_to_tray(&self) -> bool {
        self.config
            .lock()
            .ok()
            .and_then(|config| {
                config
                    .pointer("/ui/closeToTray")
                    .and_then(Value::as_bool)
            })
            .unwrap_or(true)
    }

    pub fn log_retention_days(&self) -> u64 {
        self.config
            .lock()
            .ok()
            .and_then(|config| {
                config
                    .pointer("/ui/logRetentionDays")
                    .and_then(Value::as_u64)
            })
            .unwrap_or(7)
            .clamp(1, 365)
    }
}

pub fn write_log(state: &AppState, level: &str, message: &str) {
    let now = chrono::Local::now();
    let path = state
        .paths()
        .log_dir
        .join(format!("mtool-{}.log", now.format("%Y%m%d")));
    let line = format!(
        "[{}] [{}] {}\n",
        now.format("%Y-%m-%d %H:%M:%S"),
        level,
        message
    );
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

pub fn cleanup_logs(log_dir: &Path, keep_days: u64) -> usize {
    let Ok(entries) = fs::read_dir(log_dir) else {
        return 0;
    };
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(keep_days * 24 * 3600))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|item| item.to_str()) != Some("log") {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if modified < cutoff && fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn clear_logs(log_dir: &Path) -> Result<usize, String> {
    let entries = fs::read_dir(log_dir).map_err(|error| format!("读取日志目录失败：{error}"))?;
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|item| item.to_str()) == Some("log")
            && fs::remove_file(path).is_ok()
        {
            removed += 1;
        }
    }
    Ok(removed)
}
