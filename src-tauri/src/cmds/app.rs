use crate::state::{
    cleanup_logs, clear_logs, default_config, merge_values, save_config_atomic, write_log, AppState,
};
use serde::Serialize;
use std::path::Path;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPathsDto {
    root: String,
    config_path: String,
    data_dir: String,
    log_dir: String,
    version: String,
}

fn to_dto(paths: crate::state::AppPaths) -> AppPathsDto {
    AppPathsDto {
        root: paths.root.to_string_lossy().to_string(),
        config_path: paths.config_path.to_string_lossy().to_string(),
        data_dir: paths.data_dir.to_string_lossy().to_string(),
        log_dir: paths.log_dir.to_string_lossy().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

#[tauri::command]
pub fn app_get_config(state: State<'_, AppState>) -> serde_json::Value {
    state
        .config
        .lock()
        .map(|config| config.clone())
        .unwrap_or_else(|_| default_config())
}

#[tauri::command]
pub fn app_set_config(state: State<'_, AppState>, config: serde_json::Value) -> Result<(), String> {
    let mut merged = default_config();
    merge_values(&mut merged, &config);
    save_config_atomic(&state.paths().config_path, &merged)?;
    if let Ok(mut current) = state.config.lock() {
        *current = merged;
    }
    Ok(())
}

#[tauri::command]
pub fn app_get_paths(state: State<'_, AppState>) -> AppPathsDto {
    to_dto(state.paths())
}

#[tauri::command]
pub fn app_set_data_dir(state: State<'_, AppState>, path: String) -> Result<AppPathsDto, String> {
    let paths = state.change_data_dir(&path)?;
    write_log(
        &state,
        "INFO",
        &format!("数据目录已切换：{}", paths.root.to_string_lossy()),
    );
    Ok(to_dto(paths))
}

#[tauri::command]
pub fn app_cleanup_logs(state: State<'_, AppState>, days: Option<u64>) -> usize {
    let keep_days = days.unwrap_or_else(|| state.log_retention_days()).clamp(1, 365);
    cleanup_logs(&state.paths().log_dir, keep_days)
}

#[tauri::command]
pub fn app_clear_logs(state: State<'_, AppState>) -> Result<usize, String> {
    clear_logs(&state.paths().log_dir)
}

#[tauri::command]
pub fn app_open_path(path: String) -> Result<(), String> {
    let target = Path::new(&path);
    if target.is_file() {
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", target.to_string_lossy()))
            .spawn()
            .map_err(|error| format!("打开资源管理器失败：{error}"))?;
    } else {
        std::process::Command::new("explorer.exe")
            .arg(target)
            .spawn()
            .map_err(|error| format!("打开目录失败：{error}"))?;
    }
    Ok(())
}

#[tauri::command]
pub fn app_is_dir(path: String) -> bool {
    Path::new(&path).is_dir()
}

#[tauri::command]
pub fn app_open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("只允许打开 HTTPS 链接".to_string());
    }
    open_with_shell("open", &url)
}

#[tauri::command]
pub fn app_open_file(path: String) -> Result<(), String> {
    if !Path::new(&path).is_file() {
        return Err(format!("文件不存在：{path}"));
    }
    open_with_shell("open", &path)
}

fn open_with_shell(operation: &str, target: &str) -> Result<(), String> {
    let operation: Vec<u16> = operation.encode_utf16().chain(std::iter::once(0)).collect();
    let target: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err(format!("打开失败（返回值 {}）", result as isize));
    }
    Ok(())
}

#[tauri::command]
pub fn app_log(state: State<'_, AppState>, level: String, message: String) {
    write_log(&state, &level, &message);
}

#[tauri::command]
pub fn app_get_autostart(app: AppHandle) -> Result<bool, String> {
    app.autolaunch()
        .is_enabled()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn app_set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    let manager = app.autolaunch();
    if enabled {
        manager.enable().map_err(|error| error.to_string())
    } else {
        manager.disable().map_err(|error| error.to_string())
    }
}

/// 删除文件到回收站（可恢复）。失败不静默永久删除。
#[tauri::command]
pub fn app_delete_files(paths: Vec<String>) -> Result<usize, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, SHFILEOPSTRUCTW, FO_DELETE, FOF_ALLOWUNDO, FOF_NOERRORUI,
        FOF_NOCONFIRMATION, FOF_SILENT,
    };

    if paths.is_empty() {
        return Ok(0);
    }
    let mut from: Vec<u16> = Vec::new();
    for path in &paths {
        if !Path::new(path).is_file() {
            return Err(format!("文件不存在：{path}"));
        }
        for unit in std::ffi::OsStr::new(path).encode_wide() {
            from.push(unit);
        }
        from.push(0);
    }
    from.push(0);

    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 {
        return Err(format!("删除失败（系统错误 {code}）"));
    }
    if op.fAnyOperationsAborted != 0 {
        return Err("删除被中止".to_string());
    }
    Ok(paths.len())
}