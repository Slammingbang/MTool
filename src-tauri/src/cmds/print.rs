use crate::state::{write_log, AppState};
use serde::Serialize;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Graphics::Printing::{
    ClosePrinter, EnumJobsW, EnumPrintersW, GetDefaultPrinterW, GetPrinterW, OpenPrinterW,
    SetJobW, SetPrinterW, JOB_CONTROL_CANCEL, JOB_INFO_1W, PRINTER_ALL_ACCESS,
    PRINTER_CONTROL_PURGE, PRINTER_DEFAULTSW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL,
    PRINTER_HANDLE, PRINTER_INFO_2W,
};
use windows_sys::Win32::Storage::Xps::{DeviceCapabilitiesW, DC_DUPLEX};
use windows_sys::Win32::UI::Shell::ShellExecuteW;

const PRINTER_ATTRIBUTE_DEFAULT: u32 = 0x0000_0004;
const PRINTER_ATTRIBUTE_WORK_OFFLINE: u32 = 0x0000_0400;

const PRINTER_STATUS_PAUSED: u32 = 0x0000_0001;
const PRINTER_STATUS_ERROR: u32 = 0x0000_0002;
const PRINTER_STATUS_PAPER_JAM: u32 = 0x0000_0008;
const PRINTER_STATUS_PAPER_OUT: u32 = 0x0000_0010;
const PRINTER_STATUS_OFFLINE: u32 = 0x0000_0080;
const PRINTER_STATUS_PRINTING: u32 = 0x0000_0400;
const PRINTER_STATUS_NOT_AVAILABLE: u32 = 0x0000_1000;
const PRINTER_STATUS_DOOR_OPEN: u32 = 0x0040_0000;
const PRINTER_STATUS_NO_TONER: u32 = 0x0004_0000;

const DC_DUPLEX_CAP: u16 = DC_DUPLEX;
const SW_SHOWNORMAL: i32 = 1;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 目录列表与金额识别分两步：切换目录只读文件元数据，
/// 金额/页数在后台按文件逐个提取并 emit 更新；新目录开始时旧任务自动作废。
static DETAIL_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PrinterInfo {
    name: String,
    port_name: String,
    status: String,
    status_code: u32,
    is_default: bool,
    supports_duplex: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PdfItem {
    name: String,
    path: String,
    size: u64,
    pages: Option<u32>,
    mtime: u64,
    kind: String,
    printable: bool,
    amount: Option<f64>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PrintFailure {
    path: String,
    name: String,
    reason: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PrintReport {
    ok: Vec<String>,
    failed: Vec<PrintFailure>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PrintEngineStatus {
    available: bool,
    path: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct QueueJob {
    job_id: u32,
    document: String,
    status: String,
    status_code: u32,
    pages: u32,
    pages_printed: u32,
    position: u32,
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn pcwstr_to_string(pointer: *const u16) -> String {
    if pointer.is_null() {
        return String::new();
    }
    let mut length = 0usize;
    while *pointer.add(length) != 0 {
        length += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(pointer, length))
}

fn status_text(status: u32, attributes: u32) -> String {
    if status == 0 && attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE == 0 {
        return "正常".to_string();
    }
    if status & PRINTER_STATUS_OFFLINE != 0 || attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0 {
        return "离线".to_string();
    }
    if status & PRINTER_STATUS_PAUSED != 0 {
        return "已暂停".to_string();
    }
    if status & PRINTER_STATUS_PAPER_JAM != 0 {
        return "卡纸".to_string();
    }
    if status & PRINTER_STATUS_PAPER_OUT != 0 {
        return "缺纸".to_string();
    }
    if status & PRINTER_STATUS_NO_TONER != 0 {
        return "缺墨粉".to_string();
    }
    if status & PRINTER_STATUS_DOOR_OPEN != 0 {
        return "舱门未关".to_string();
    }
    if status & PRINTER_STATUS_NOT_AVAILABLE != 0 {
        return "不可用".to_string();
    }
    if status & PRINTER_STATUS_ERROR != 0 {
        return "错误".to_string();
    }
    if status & PRINTER_STATUS_PRINTING != 0 {
        return "打印中".to_string();
    }
    "就绪".to_string()
}

fn default_printer_name() -> Option<String> {
    unsafe {
        let mut size: u32 = 0;
        GetDefaultPrinterW(std::ptr::null_mut(), &mut size);
        if size == 0 {
            return None;
        }
        let mut buffer = vec![0u16; size as usize];
        if GetDefaultPrinterW(buffer.as_mut_ptr(), &mut size) == 0 {
            return None;
        }
        let length = (size as usize).saturating_sub(1);
        Some(String::from_utf16_lossy(&buffer[..length]))
    }
}

fn supports_duplex(name: &str, port: &str) -> bool {
    let name_wide = wide(name);
    let port_wide = wide(port);
    unsafe {
        DeviceCapabilitiesW(
            name_wide.as_ptr(),
            port_wide.as_ptr(),
            DC_DUPLEX_CAP,
            std::ptr::null_mut(),
            std::ptr::null(),
        ) > 0
    }
}

pub fn enum_printers() -> Result<Vec<PrinterInfo>, String> {
    unsafe {
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let mut needed: u32 = 0;
        let mut returned: u32 = 0;
        EnumPrintersW(
            flags,
            std::ptr::null(),
            2,
            std::ptr::null_mut(),
            0,
            &mut needed,
            &mut returned,
        );
        if needed == 0 {
            return Ok(Vec::new());
        }
        let mut buffer = vec![0u64; (needed as usize + 7) / 8];
        let result = EnumPrintersW(
            flags,
            std::ptr::null(),
            2,
            buffer.as_mut_ptr() as *mut u8,
            needed,
            &mut needed,
            &mut returned,
        );
        if result == 0 {
            return Err(format!("枚举打印机失败（错误码 {}）", GetLastError()));
        }
        let default_name = default_printer_name();
        let infos = std::slice::from_raw_parts(
            buffer.as_ptr() as *const PRINTER_INFO_2W,
            returned as usize,
        );
        let mut printers = Vec::with_capacity(infos.len());
        for info in infos {
            let name = pcwstr_to_string(info.pPrinterName);
            let port = pcwstr_to_string(info.pPortName);
            if name.is_empty() {
                continue;
            }
            let is_default = info.Attributes & PRINTER_ATTRIBUTE_DEFAULT != 0
                || default_name.as_deref() == Some(name.as_str());
            printers.push(PrinterInfo {
                status: status_text(info.Status, info.Attributes),
                status_code: info.Status,
                is_default,
                supports_duplex: supports_duplex(&name, &port),
                name,
                port_name: port,
            });
        }
        printers.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
        Ok(printers)
    }
}

#[tauri::command]
pub fn print_list_printers() -> Result<Vec<PrinterInfo>, String> {
    enum_printers()
}

fn page_count(path: &Path) -> Option<u32> {
    lopdf::Document::load(path)
        .ok()
        .map(|document| document.get_pages().len() as u32)
}

fn mtime_ms(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

type AmountCache = HashMap<PathBuf, (u64, u64, Option<f64>)>;
type PageCache = HashMap<PathBuf, (u64, u64, Option<u32>)>;

fn amount_cache() -> &'static Mutex<AmountCache> {
    static CACHE: OnceLock<Mutex<AmountCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn page_cache() -> &'static Mutex<PageCache> {
    static CACHE: OnceLock<Mutex<PageCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cached_amount(path: &Path, size: u64, mtime: u64) -> Option<Option<f64>> {
    let cache = amount_cache().lock().ok()?;
    cache
        .get(path)
        .filter(|(cached_size, cached_mtime, _)| *cached_size == size && *cached_mtime == mtime)
        .map(|(_, _, amount)| *amount)
}

fn remember_amount(path: &Path, size: u64, mtime: u64, amount: Option<f64>) {
    if let Ok(mut cache) = amount_cache().lock() {
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(path.to_path_buf(), (size, mtime, amount));
    }
}

fn cached_pages(path: &Path, size: u64, mtime: u64) -> Option<Option<u32>> {
    let cache = page_cache().lock().ok()?;
    cache
        .get(path)
        .filter(|(cached_size, cached_mtime, _)| *cached_size == size && *cached_mtime == mtime)
        .map(|(_, _, pages)| *pages)
}

fn remember_pages(path: &Path, size: u64, mtime: u64, pages: Option<u32>) {
    if let Ok(mut cache) = page_cache().lock() {
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(path.to_path_buf(), (size, mtime, pages));
    }
}

/// 改名后把金额/页数缓存迁到新路径，主列表刷新时无需重新解析或 OCR。
pub(crate) fn remap_file_caches(old_path: &Path, new_path: &Path) {
    if let Ok(mut cache) = amount_cache().lock() {
        if let Some(entry) = cache.remove(old_path) {
            cache.insert(new_path.to_path_buf(), entry);
        }
    }
    if let Ok(mut cache) = page_cache().lock() {
        if let Some(entry) = cache.remove(old_path) {
            cache.insert(new_path.to_path_buf(), entry);
        }
    }
}

fn scan_dir(dir: &str) -> Result<Vec<PdfItem>, String> {
    let root = PathBuf::from(dir);
    if !root.is_dir() {
        return Err(format!("目录不存在或无法访问：{dir}"));
    }
    let entries = fs::read_dir(&root).map_err(|error| format!("读取目录失败：{error}"))?;
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let extension = path
            .extension()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_lowercase();
        if !matches!(
            extension.as_str(),
            "pdf" | "ofd" | "xml" | "jpg" | "jpeg" | "png"
        ) {
            continue;
        }
        let is_pdf = extension == "pdf";
        let is_ofd = extension == "ofd";
        let kind = if is_pdf {
            "pdf"
        } else if is_ofd {
            "ofd"
        } else if extension == "xml" {
            "xml"
        } else {
            "image"
        };
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let name = path
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_string();
        let size = metadata.len();
        let mtime = mtime_ms(&metadata);
        let pages = if is_pdf {
            cached_pages(&path, size, mtime).flatten()
        } else {
            None
        };
        items.push(PdfItem {
            name,
            path: path.to_string_lossy().to_string(),
            size,
            pages,
            mtime,
            kind: kind.to_string(),
            printable: is_pdf || is_ofd,
            amount: cached_amount(&path, size, mtime).flatten(),
        });
    }
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(items)
}

#[tauri::command]
pub async fn print_scan_pdfs(dir: String) -> Result<Vec<PdfItem>, String> {
    // 列表刷新即取消上一轮仍在进行的后台识别。
    DETAIL_GENERATION.fetch_add(1, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || scan_dir(&dir))
        .await
        .map_err(|error| format!("扫描任务失败：{error}"))?
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ScanDetail {
    dir: String,
    path: String,
    amount: Option<f64>,
    pages: Option<u32>,
}

fn scan_details_blocking(app: &AppHandle, dir: &str, generation: u64) -> Result<(), String> {
    let root = PathBuf::from(dir);
    if !root.is_dir() {
        return Err(format!("目录不存在或无法访问：{dir}"));
    }
    let mut entries: Vec<(u8, String, PathBuf, String, u64, u64)> = Vec::new();
    for entry in fs::read_dir(&root)
        .map_err(|error| format!("读取目录失败：{error}"))?
        .flatten()
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let extension = path
            .extension()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_lowercase();
        let rank = match extension.as_str() {
            "xml" => 0u8,
            "pdf" => 1,
            "ofd" => 2,
            "jpg" | "jpeg" | "png" => 3,
            _ => continue,
        };
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let name = path
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_lowercase();
        entries.push((
            rank,
            name,
            path,
            extension,
            metadata.len(),
            mtime_ms(&metadata),
        ));
    }
    // 先处理便宜的结构化文件，最后才 OCR 图片，避免大图拖慢其它金额显示。
    entries.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    for (_, _, path, extension, size, mtime) in entries {
        if DETAIL_GENERATION.load(Ordering::SeqCst) != generation {
            return Ok(());
        }
        let pages = if extension == "pdf" {
            match cached_pages(&path, size, mtime) {
                Some(value) => value,
                None => {
                    let value = page_count(&path);
                    remember_pages(&path, size, mtime, value);
                    value
                }
            }
        } else {
            None
        };
        let amount = match cached_amount(&path, size, mtime) {
            Some(value) => value,
            None => {
                let value = crate::cmds::rename::amount_for_file(app, &path);
                remember_amount(&path, size, mtime, value);
                value
            }
        };
        if DETAIL_GENERATION.load(Ordering::SeqCst) != generation {
            return Ok(());
        }
        let _ = app.emit(
            "print-scan-detail",
            ScanDetail {
                dir: dir.to_string(),
                path: path.to_string_lossy().to_string(),
                amount,
                pages,
            },
        );
    }
    let _ = app.emit("print-scan-done", serde_json::json!({ "dir": dir }));
    Ok(())
}

#[tauri::command]
pub async fn print_scan_details(app: AppHandle, dir: String) -> Result<(), String> {
    let generation = DETAIL_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn_blocking(move || scan_details_blocking(&app, &dir, generation))
        .await
        .map_err(|error| format!("识别金额任务失败：{error}"))?
}

fn find_sumatra(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(resource_dir) = app.path().resource_dir() {
        let candidate = resource_dir.join("bin").join("SumatraPDF.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join("bin").join("SumatraPDF.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let dev_candidate = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("bin")
        .join("SumatraPDF.exe");
    if dev_candidate.is_file() {
        return Some(dev_candidate);
    }
    None
}

fn find_wps() -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Kingsoft").join("WPS Office"));
    }
    if let Ok(program_files) = std::env::var("PROGRAMFILES") {
        roots.push(PathBuf::from(program_files).join("Kingsoft").join("WPS Office"));
    }
    roots.push(PathBuf::from("D:\\tool\\WPS Office"));
    for root in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let candidate = entry.path().join("office6").join("wps.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn print_with_wps(exe: &Path, file: &str) -> Result<(), String> {
    let status = Command::new(exe)
        .args(["/x", "/p", file])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|error| format!("启动 WPS 打印失败：{error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("WPS 打印 OFD 失败，退出码：{:?}", status.code()))
    }
}

#[tauri::command]
pub fn print_engine_status(app: AppHandle) -> PrintEngineStatus {
    match find_sumatra(&app) {
        Some(path) => PrintEngineStatus {
            available: true,
            path: Some(path.to_string_lossy().to_string()),
        },
        None => PrintEngineStatus {
            available: false,
            path: None,
        },
    }
}

fn job_status_text(status: u32) -> String {
    const JOB_STATUS_PAUSED: u32 = 0x0000_0001;
    const JOB_STATUS_ERROR: u32 = 0x0000_0002;
    const JOB_STATUS_SPOOLING: u32 = 0x0000_0008;
    const JOB_STATUS_PRINTING: u32 = 0x0000_0010;
    const JOB_STATUS_OFFLINE: u32 = 0x0000_0020;
    const JOB_STATUS_PAPEROUT: u32 = 0x0000_0040;
    const JOB_STATUS_PRINTED: u32 = 0x0000_0080;
    const JOB_STATUS_BLOCKED_DEVQ: u32 = 0x0000_0200;
    const JOB_STATUS_USER_INTERVENTION: u32 = 0x0000_0400;
    const JOB_STATUS_COMPLETE: u32 = 0x0000_1000;

    if status & JOB_STATUS_ERROR != 0 {
        "错误".to_string()
    } else if status & JOB_STATUS_PAUSED != 0 {
        "已暂停".to_string()
    } else if status & JOB_STATUS_OFFLINE != 0 {
        "离线".to_string()
    } else if status & JOB_STATUS_PAPEROUT != 0 {
        "缺纸".to_string()
    } else if status & JOB_STATUS_USER_INTERVENTION != 0 {
        "需要人工处理".to_string()
    } else if status & JOB_STATUS_BLOCKED_DEVQ != 0 {
        "等待打印机".to_string()
    } else if status & JOB_STATUS_PRINTING != 0 {
        "打印中".to_string()
    } else if status & JOB_STATUS_SPOOLING != 0 {
        "生成中".to_string()
    } else if status & (JOB_STATUS_COMPLETE | JOB_STATUS_PRINTED) != 0 {
        "已完成".to_string()
    } else {
        "排队中".to_string()
    }
}

#[tauri::command]
pub fn print_list_queue(printer: String) -> Result<Vec<QueueJob>, String> {
    let printer_name = if printer.trim().is_empty() {
        default_printer_name().ok_or_else(|| "没有可用的默认打印机".to_string())?
    } else {
        printer.trim().to_string()
    };
    let printer_wide = wide(&printer_name);
    unsafe {
        let mut handle = PRINTER_HANDLE::default();
        if OpenPrinterW(printer_wide.as_ptr(), &mut handle, std::ptr::null()) == 0 {
            return Err(format!("无法打开打印机：{printer_name}"));
        }
        let mut needed: u32 = 0;
        let mut returned: u32 = 0;
        EnumJobsW(
            handle,
            0,
            0xFFFF_FFFF,
            1,
            std::ptr::null_mut(),
            0,
            &mut needed,
            &mut returned,
        );
        if needed == 0 {
            ClosePrinter(handle);
            return Ok(Vec::new());
        }
        let mut buffer = vec![0u64; (needed as usize + 7) / 8];
        let ok = EnumJobsW(
            handle,
            0,
            0xFFFF_FFFF,
            1,
            buffer.as_mut_ptr() as *mut u8,
            needed,
            &mut needed,
            &mut returned,
        );
        if ok == 0 {
            ClosePrinter(handle);
            return Err(format!("读取打印队列失败（错误码 {}）", GetLastError()));
        }
        let jobs = std::slice::from_raw_parts(
            buffer.as_ptr() as *const JOB_INFO_1W,
            returned as usize,
        );
        let result = jobs
            .iter()
            .map(|job| QueueJob {
                job_id: job.JobId,
                document: pcwstr_to_string(job.pDocument),
                status: job_status_text(job.Status),
                status_code: job.Status,
                pages: job.TotalPages,
                pages_printed: job.PagesPrinted,
                position: job.Position,
            })
            .collect();
        ClosePrinter(handle);
        Ok(result)
    }
}

fn open_printer_handle(name: &str, access: Option<u32>) -> Option<PRINTER_HANDLE> {
    let name_wide = wide(name);
    unsafe {
        let mut handle = PRINTER_HANDLE::default();
        let defaults = access.map(|desired| PRINTER_DEFAULTSW {
            DesiredAccess: desired,
            ..Default::default()
        });
        let defaults_ptr = defaults
            .as_ref()
            .map_or(std::ptr::null(), |defaults| defaults as *const _);
        if OpenPrinterW(name_wide.as_ptr(), &mut handle, defaults_ptr) == 0 {
            None
        } else {
            Some(handle)
        }
    }
}

fn cancel_queue_jobs(handle: PRINTER_HANDLE, jobs: &[QueueJob]) -> usize {
    let mut canceled = 0;
    for job in jobs {
        let result = unsafe { SetJobW(handle, job.job_id, 0, std::ptr::null(), JOB_CONTROL_CANCEL) };
        if result != 0 {
            canceled += 1;
        }
    }
    canceled
}

#[tauri::command]
pub fn print_clear_queue(state: State<'_, AppState>, printer: String) -> Result<usize, String> {
    let printer_name = if printer.trim().is_empty() {
        default_printer_name().ok_or_else(|| "没有可用的默认打印机".to_string())?
    } else {
        printer.trim().to_string()
    };
    let jobs = print_list_queue(printer_name.clone())?;
    let total = jobs.len();
    if total == 0 {
        return Ok(0);
    }

    let mut canceled = 0;
    if let Some(handle) = open_printer_handle(&printer_name, None) {
        canceled = cancel_queue_jobs(handle, &jobs);
        unsafe {
            ClosePrinter(handle);
        }
    }

    if print_list_queue(printer_name.clone())?.is_empty() {
        write_log(
            &state,
            "WARN",
            &format!("已清除打印机「{printer_name}」队列中的 {canceled}/{total} 个任务"),
        );
        return Ok(canceled);
    }

    if let Some(handle) = open_printer_handle(&printer_name, Some(PRINTER_ALL_ACCESS)) {
        let ok = unsafe { SetPrinterW(handle, 0, std::ptr::null(), PRINTER_CONTROL_PURGE) };
        unsafe {
            ClosePrinter(handle);
        }
        if ok != 0 {
            write_log(
                &state,
                "WARN",
                &format!("已清除打印机「{printer_name}」队列中的 {total} 个任务"),
            );
            return Ok(total);
        }
    }

    Err(format!(
        "清除打印队列失败：还有 {} 个任务未取消，请检查打印机权限或到 Windows 打印队列手动删除。",
        print_list_queue(printer_name).map(|jobs| jobs.len()).unwrap_or(0)
    ))
}

fn print_with_sumatra(
    exe: &Path,
    path: &str,
    printer: &str,
    copies: u32,
    duplex: &str,
) -> Result<(), String> {
    let mut settings = format!("{}x", copies.max(1));
    match duplex {
        "duplexlong" => settings.push_str(",duplexlong"),
        "duplexshort" => settings.push_str(",duplexshort"),
        _ => settings.push_str(",simplex"),
    }
    let mut command = Command::new(exe);
    command
        .arg("-print-to")
        .arg(printer)
        .arg("-silent")
        .arg("-print-settings")
        .arg(settings)
        .arg(path)
        .creation_flags(CREATE_NO_WINDOW);
    let mut child = command
        .spawn()
        .map_err(|error| format!("启动打印引擎失败：{error}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                return Err(format!(
                    "打印引擎退出码：{}",
                    status.code().unwrap_or(-1)
                ));
            }
            Ok(None) => {
                if started.elapsed() > Duration::from_secs(120) {
                    let _ = child.kill();
                    return Err("打印超时（120 秒）".to_string());
                }
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(error) => return Err(format!("等待打印进程失败：{error}")),
        }
    }
}

fn print_with_shell(path: &str) -> Result<(), String> {
    let operation = wide("print");
    let file = wide(path);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err(format!("系统打印动词调用失败（返回值 {}）", result as isize));
    }
    std::thread::sleep(Duration::from_millis(800));
    Ok(())
}

fn printer_job_count(name: &str) -> Option<u32> {
    let name_wide = wide(name);
    unsafe {
        let mut handle = PRINTER_HANDLE::default();
        if OpenPrinterW(name_wide.as_ptr(), &mut handle, std::ptr::null()) == 0 {
            return None;
        }
        let mut needed: u32 = 0;
        GetPrinterW(handle, 2, std::ptr::null_mut(), 0, &mut needed);
        let result = if needed == 0 {
            Some(0)
        } else {
            let mut buffer = vec![0u64; (needed as usize + 7) / 8];
            let ok = GetPrinterW(
                handle,
                2,
                buffer.as_mut_ptr() as *mut u8,
                needed,
                &mut needed,
            );
            if ok == 0 {
                None
            } else {
                let info = &*(buffer.as_ptr() as *const PRINTER_INFO_2W);
                Some(info.cJobs)
            }
        };
        ClosePrinter(handle);
        result
    }
}

fn wait_queue_drain(printer: &str, timeout: Duration) {
    let started = Instant::now();
    while started.elapsed() < timeout {
        match printer_job_count(printer) {
            Some(0) => return,
            Some(_) => std::thread::sleep(Duration::from_millis(250)),
            None => return,
        }
    }
}

fn append_history(
    state: &AppState,
    printer: &str,
    copies: u32,
    duplex: &str,
    total: usize,
    ok: usize,
    failed: usize,
    files: &[serde_json::Value],
    started_at: &str,
    duration_ms: u64,
) {
    let dir = state.paths().data_dir.join("print");
    let _ = fs::create_dir_all(&dir);
    let finished_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);
    let entry = serde_json::json!({
        "time": chrono::Local::now().to_rfc3339(),
        "startedAt": started_at,
        "finishedAtMs": finished_at_ms,
        "durationMs": duration_ms,
        "printer": printer,
        "copies": copies,
        "duplex": duplex,
        "total": total,
        "ok": ok,
        "failed": failed,
        "files": files
    });
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("history.jsonl"))
    {
        let _ = writeln!(file, "{}", entry);
    }
}

#[tauri::command]
pub fn print_get_history(state: State<'_, AppState>, limit: Option<usize>) -> Vec<serde_json::Value> {
    let path = state.paths().data_dir.join("print").join("history.jsonl");
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut entries: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .collect();
    entries.reverse();
    entries.truncate(limit.unwrap_or(100).clamp(1, 500));
    entries
}

#[tauri::command]
pub fn print_clear_history(state: State<'_, AppState>) -> Result<usize, String> {
    let path = state.paths().data_dir.join("print").join("history.jsonl");
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(0);
    };
    let count = text.lines().filter(|line| !line.trim().is_empty()).count();
    fs::remove_file(&path).map_err(|error| format!("删除打印日志失败：{error}"))?;
    write_log(&state, "WARN", &format!("已清空打印日志，共 {count} 条记录"));
    Ok(count)
}

#[tauri::command]
pub async fn print_files(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    printer: String,
    copies: u32,
    duplex: String,
) -> Result<PrintReport, String> {
    if paths.is_empty() {
        return Ok(PrintReport {
            ok: Vec::new(),
            failed: Vec::new(),
        });
    }
    let printer_name = if printer.trim().is_empty() {
        default_printer_name().ok_or_else(|| "没有可用的默认打印机".to_string())?
    } else {
        printer.trim().to_string()
    };
    let printers = enum_printers()?;
    let wait_queue = if let Some(info) = printers.iter().find(|item| item.name == printer_name) {
        let ready = info.status == "正常" || info.status == "打印中" || info.status == "就绪";
        if !ready {
            write_log(
                &state,
                "WARN",
                &format!("打印机「{}」当前状态：{}，仍继续尝试打印", printer_name, info.status),
            );
        }
        ready
    } else {
        return Err(format!("找不到打印机：{printer_name}"));
    };

    let sumatra = find_sumatra(&app);
    if sumatra.is_none() {
        write_log(
            &state,
            "WARN",
            "未找到 SumatraPDF，退回系统打印动词（默认打印机、1 份、单面）",
        );
    }
    let total = paths.len();
    let started_at = chrono::Local::now().to_rfc3339();
    let run_started = Instant::now();
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    let mut file_results: Vec<serde_json::Value> = Vec::with_capacity(total);

    for (index, path) in paths.iter().enumerate() {
        let name = Path::new(path)
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or(path)
            .to_string();
        let _ = app.emit(
            "print-progress",
            serde_json::json!({
                "index": index,
                "total": total,
                "name": name,
                "ok": serde_json::Value::Null
            }),
        );

        let is_ofd = Path::new(path)
            .extension()
            .and_then(OsStr::to_str)
            .map(|extension| extension.eq_ignore_ascii_case("ofd"))
            .unwrap_or(false);
        let result = if !Path::new(path).is_file() {
            Err("文件不存在或已被移动".to_string())
        } else if is_ofd {
            match find_wps() {
                Some(exe) => {
                    let file = path.clone();
                    match tauri::async_runtime::spawn_blocking(move || {
                        print_with_wps(&exe, &file)
                    })
                    .await
                    {
                        Ok(result) => result,
                        Err(error) => Err(format!("OFD 打印任务失败：{error}")),
                    }
                }
                None => Err("找不到 WPS，无法打印 OFD 文件".to_string()),
            }
        } else if let Some(exe) = &sumatra {
            let exe = exe.clone();
            let file = path.clone();
            let target = printer_name.clone();
            let duplex_mode = duplex.clone();
            match tauri::async_runtime::spawn_blocking(move || {
                print_with_sumatra(&exe, &file, &target, copies, &duplex_mode)
            })
            .await
            {
                Ok(result) => result,
                Err(error) => Err(format!("打印任务失败：{error}")),
            }
        } else {
            print_with_shell(path)
        };

        match result {
            Ok(()) => {
                ok.push(path.clone());
                file_results.push(serde_json::json!({
                    "path": path,
                    "name": name,
                    "ok": true,
                    "reason": serde_json::Value::Null
                }));
                let _ = app.emit(
                    "print-progress",
                    serde_json::json!({
                        "index": index + 1,
                        "total": total,
                        "name": name,
                        "ok": true
                    }),
                );
                if wait_queue {
                    std::thread::sleep(Duration::from_millis(250));
                    wait_queue_drain(&printer_name, Duration::from_secs(90));
                }
            }
            Err(reason) => {
                failed.push(PrintFailure {
                    path: path.clone(),
                    name: name.clone(),
                    reason: reason.clone(),
                });
                file_results.push(serde_json::json!({
                    "path": path,
                    "name": name,
                    "ok": false,
                    "reason": reason
                }));
                let _ = app.emit(
                    "print-progress",
                    serde_json::json!({
                        "index": index + 1,
                        "total": total,
                        "name": name,
                        "ok": false
                    }),
                );
            }
        }
    }

    append_history(
        &state,
        &printer_name,
        copies,
        &duplex,
        total,
        ok.len(),
        failed.len(),
        &file_results,
        &started_at,
        run_started.elapsed().as_millis() as u64,
    );
    write_log(
        &state,
        "INFO",
        &format!(
            "打印完成：{} 成功 / {} 失败（共 {}），打印机={}，份数={}，双面={}",
            ok.len(),
            failed.len(),
            total,
            printer_name,
            copies,
            duplex
        ),
    );

    Ok(PrintReport { ok, failed })
}
