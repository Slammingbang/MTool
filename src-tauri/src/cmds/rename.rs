use crate::state::{write_log, AppState};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use pdfium_render::prelude::*;
use regex::Regex;
use roxmltree::Document;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RenameItem {
    old_path: String,
    old_name: String,
    new_name: String,
    kind: String,
    detail: String,
    status: String,
    is_image: bool,
    mtime: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameApplyItem {
    old_path: String,
    new_name: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RenameFailure {
    path: String,
    name: String,
    reason: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RenameResult {
    ok: Vec<String>,
    failed: Vec<RenameFailure>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RenameSuggest {
    new_name: String,
    kind: String,
    status: String,
    detail: String,
    group: Vec<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PreviewData {
    kind: String,
    name: String,
    data_url: Option<String>,
    text: Option<String>,
}

#[derive(Clone, Default)]
struct DocInfo {
    kind: String,
    date: String,
    name: String,
    vehicle: String,
    from: String,
    to: String,
    amount: String,
    seller: String,
    buyer: String,
    invoice: String,
    detail: String,
    simple: bool,
}

struct Candidate {
    old_path: PathBuf,
    old_name: String,
    ext: String,
    mtime: u64,
    is_image: bool,
    info: DocInfo,
}

/// 一页 PDF 的两种文本顺序：all 是 PDF 内容流顺序（通常最完整），layout 是按坐标
/// 重排的阅读顺序（对表格/票据有校正作用，但偶尔会把小数点甩到别的行）。
/// 两者分开保存，解析时各算一遍再按字段补齐，避免把两份文本拼在一起造成金额串位。
#[derive(Default)]
struct PdfText {
    all: String,
    layout: String,
}

fn is_cjk(ch: char) -> bool {
    matches!(ch as u32, 0x3400..=0x9fff)
}

fn compact(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn is_cjk_token(value: &str) -> bool {
    let mut count = 0;
    for ch in value.chars() {
        if !is_cjk(ch) {
            return false;
        }
        count += 1;
    }
    (2..=4).contains(&count)
}

fn clean_part(value: &str) -> String {
    value
        .trim()
        .trim_matches(|ch: char| ch == '.' || ch == ' ')
        .chars()
        .filter(|ch| !matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .filter(|ch| !ch.is_control())
        .collect::<String>()
}

fn file_stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(name)
        .to_string()
}

fn file_ext(path: &Path) -> String {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_lowercase()
}

fn mtime_of(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn hash_file(path: &Path) -> Option<String> {
    let data = fs::read(path).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(data);
    Some(format!("{:x}", hasher.finalize()))
}

pub(crate) fn find_pdfium(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(resource_dir) = app.path().resource_dir() {
        let candidate = resource_dir.join("bin").join("pdfium.dll");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join("bin").join("pdfium.dll");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let candidate = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("bin")
        .join("pdfium.dll");
    candidate.is_file().then_some(candidate)
}

pub(crate) fn pdfium_from_path(dll_path: &Path) -> Result<&'static Pdfium, String> {
    static INSTANCE: OnceLock<Result<Pdfium, String>> = OnceLock::new();
    INSTANCE
        .get_or_init(|| {
            let bindings = Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(
                dll_path.parent().unwrap_or_else(|| Path::new(".")),
            ))
            .or_else(|_| Pdfium::bind_to_library(dll_path))
            .map_err(|error| format!("加载 PDF 解析库失败：{error}"))?;
            Ok(Pdfium::new(bindings))
        })
        .as_ref()
        .map_err(|error| error.clone())
}

fn text_from_segments(text: &PdfPageText<'_>) -> String {
    let mut segments: Vec<(f32, f32, String)> = text
        .segments()
        .iter()
        .map(|segment| {
            (
                segment.bounds().top().value,
                segment.bounds().left().value,
                segment.text(),
            )
        })
        .collect();
    segments.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut lines: Vec<(f32, Vec<(f32, String)>)> = Vec::new();
    for (top, left, value) in segments {
        if value.trim().is_empty() {
            continue;
        }
        let target = lines
            .last_mut()
            .filter(|(line_top, _)| (top - *line_top).abs() < 4.0);
        if let Some((_, items)) = target {
            items.push((left, value));
        } else {
            lines.push((top, vec![(left, value)]));
        }
    }
    let mut output = String::new();
    for (_, mut items) in lines {
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, value) in items {
            output.push_str(value.trim());
            output.push(' ');
        }
        output.push('\n');
    }
    output
}

fn extract_pdf_text(dll_path: &Path, path: &Path) -> Option<PdfText> {
    let pdfium = pdfium_from_path(dll_path).ok()?;
    let document = pdfium.load_pdf_from_file(path, None).ok()?;
    let mut parts_all = Vec::new();
    let mut parts_layout = Vec::new();
    for page in document.pages().iter().take(3) {
        if let Ok(text) = page.text() {
            let all = text.all();
            let segmented = text_from_segments(&text);
            if !all.trim().is_empty() {
                parts_all.push(all);
            }
            if !segmented.trim().is_empty() {
                parts_layout.push(segmented);
            }
        }
    }
    let result = PdfText {
        all: parts_all.join("\n"),
        layout: parts_layout.join("\n"),
    };
    if result.all.trim().is_empty() && result.layout.trim().is_empty() {
        None
    } else {
        Some(result)
    }
}

fn render_pdf_page(dll_path: &Path, path: &Path) -> Result<PathBuf, String> {
    let pdfium = pdfium_from_path(dll_path)?;
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|error| format!("打开 PDF 失败：{error}"))?;
    let page = document
        .pages()
        .first()
        .map_err(|error| format!("读取 PDF 首页失败：{error}"))?;
    let config = PdfRenderConfig::new()
        .set_target_width(2200)
        .set_maximum_height(3200);
    let bitmap = page
        .render_with_config(&config)
        .map_err(|error| format!("渲染 PDF 页面失败：{error}"))?;
    let image = bitmap
        .as_image()
        .map_err(|error| format!("转换 PDF 图片失败：{error}"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let target = std::env::temp_dir().join(format!("mtool-rename-{stamp}.jpg"));
    image
        .save_with_format(&target, image::ImageFormat::Jpeg)
        .map_err(|error| format!("保存 PDF 临时图片失败：{error}"))?;
    Ok(target)
}

fn preview_cache() -> &'static Mutex<HashMap<PathBuf, (u64, String)>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (u64, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cached_preview(path: &Path, mtime: u64) -> Option<String> {
    let cache = preview_cache().lock().ok()?;
    cache
        .get(path)
        .filter(|(cached_mtime, _)| *cached_mtime == mtime)
        .map(|(_, url)| url.clone())
}

fn store_preview(path: &Path, mtime: u64, url: &str) {
    if let Ok(mut cache) = preview_cache().lock() {
        if cache.len() >= 16 {
            cache.clear();
        }
        cache.insert(path.to_path_buf(), (mtime, url.to_string()));
    }
}

// 预览专用：分辨率适中 + JPEG 内存编码，避免 2200px PNG 写盘再读的低效路径。
fn render_pdf_preview_data_url(dll_path: &Path, path: &Path) -> Result<String, String> {
    let pdfium = pdfium_from_path(dll_path)?;
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|error| format!("打开 PDF 失败：{error}"))?;
    let page = document
        .pages()
        .first()
        .map_err(|error| format!("读取 PDF 首页失败：{error}"))?;
    let config = PdfRenderConfig::new()
        .set_target_width(1600)
        .set_maximum_height(2200);
    let bitmap = page
        .render_with_config(&config)
        .map_err(|error| format!("渲染 PDF 页面失败：{error}"))?;
    let image = bitmap
        .as_image()
        .map_err(|error| format!("转换 PDF 图片失败：{error}"))?;
    let mut buffer: Vec<u8> = Vec::new();
    {
        let mut cursor = std::io::Cursor::new(&mut buffer);
        image
            .write_to(&mut cursor, image::ImageFormat::Jpeg)
            .map_err(|error| format!("编码预览图失败：{error}"))?;
    }
    Ok(format!("data:image/jpeg;base64,{}", BASE64.encode(&buffer)))
}

/// 优先 PaddleOCR（准确率高），不可用或失败时回退 Windows 系统 OCR。
fn ocr_image(path: &Path) -> Result<String, String> {
    // 串行化整个「查缓存 + OCR + 回写缓存」过程：主列表后台识别和智能改名同时命中同一张图时，
    // 后到者直接复用先到者的结果，而不是排队再跑一遍模型。
    static JOB_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = JOB_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mtime = fs::metadata(path).ok().map(|meta| mtime_of(&meta)).unwrap_or(0);
    if let Ok(cache) = ocr_text_cache().lock() {
        if let Some((cached_mtime, text)) = cache.get(path) {
            if *cached_mtime == mtime {
                return Ok(text.clone());
            }
        }
    }
    let result = if crate::cmds::ocr::available() {
        match crate::cmds::ocr::ocr_text(path) {
            Ok(text) if !text.trim().is_empty() => Ok(text),
            Ok(_) => windows_ocr_image(path),
            Err(error) => {
                eprintln!("[ocr] PaddleOCR 失败，回退系统 OCR：{error}");
                windows_ocr_image(path)
            }
        }
    } else {
        windows_ocr_image(path)
    };
    if let Ok(text) = &result {
        if let Ok(mut cache) = ocr_text_cache().lock() {
            if cache.len() >= OCR_CACHE_LIMIT {
                cache.clear();
            }
            cache.insert(path.to_path_buf(), (mtime, text.clone()));
        }
    }
    result
}

fn windows_ocr_image(path: &Path) -> Result<String, String> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_TYPE};

    unsafe {
        let _ = RoInitialize(RO_INIT_TYPE(1));
    }

    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_string_lossy().as_ref()))
        .map_err(|error| format!("打开图片失败：{error}"))?
        .join()
        .map_err(|error| format!("读取图片失败：{error}"))?;
    let stream = file
        .OpenAsync(FileAccessMode::Read)
        .map_err(|error| format!("打开图片流失败：{error}"))?
        .join()
        .map_err(|error| format!("读取图片流失败：{error}"))?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|error| format!("解码图片失败：{error}"))?
        .join()
        .map_err(|error| format!("解码图片失败：{error}"))?;
    let bitmap = decoder
        .GetSoftwareBitmapAsync()
        .map_err(|error| format!("转换图片失败：{error}"))?
        .join()
        .map_err(|error| format!("转换图片失败：{error}"))?;
    let language = Language::CreateLanguage(&HSTRING::from("zh-Hans-CN"))
        .map_err(|error| format!("加载中文 OCR 失败：{error}"))?;
    let engine = OcrEngine::TryCreateFromLanguage(&language)
        .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())
        .map_err(|error| format!("系统没有可用的 OCR 语言包：{error}"))?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|error| format!("OCR 识别失败：{error}"))?
        .join()
        .map_err(|error| format!("OCR 识别失败：{error}"))?;

    let mut lines = Vec::new();
    if let Ok(line_list) = result.Lines() {
        for index in 0..line_list.Size().unwrap_or(0) {
            if let Ok(line) = line_list.GetAt(index) {
                if let Ok(text) = line.Text() {
                    let value = text.to_string();
                    if !value.trim().is_empty() {
                        lines.push(value);
                    }
                }
            }
        }
    }
    if lines.is_empty() {
        Ok(result
            .Text()
            .map_err(|error| format!("读取 OCR 结果失败：{error}"))?
            .to_string())
    } else {
        Ok(lines.join("\n"))
    }
}

fn ocr_text_cache() -> &'static Mutex<HashMap<PathBuf, (u64, String)>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (u64, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

const OCR_CACHE_LIMIT: usize = 256;

/// 文件改名后迁移缓存：路径变了但内容/mtime 没变，不必重新 OCR 或重新解析。
fn remap_ocr_caches(old_path: &Path, new_path: &Path) {
    if let Ok(mut cache) = ocr_text_cache().lock() {
        if let Some(entry) = cache.remove(old_path) {
            cache.insert(new_path.to_path_buf(), entry);
        }
    }
    if let Ok(mut cache) = preview_cache().lock() {
        if let Some(entry) = cache.remove(old_path) {
            if cache.len() < 64 {
                cache.insert(new_path.to_path_buf(), entry);
            }
        }
    }
}

/// 图片型 PDF：渲染首页 + OCR，结果按 (路径, mtime) 缓存，重复识别不再重复 OCR。
fn ocr_pdf_page_cached(dll_path: &Path, path: &Path) -> Option<String> {
    let mtime = fs::metadata(path).ok().map(|meta| mtime_of(&meta)).unwrap_or(0);
    if let Ok(cache) = ocr_text_cache().lock() {
        if let Some((cached_mtime, text)) = cache.get(path) {
            if *cached_mtime == mtime {
                return Some(text.clone());
            }
        }
    }
    let image_path = render_pdf_page(dll_path, path).ok()?;
    let result = ocr_image(&image_path).ok();
    let _ = fs::remove_file(image_path);
    if let Some(text) = &result {
        if let Ok(mut cache) = ocr_text_cache().lock() {
            if cache.len() >= OCR_CACHE_LIMIT {
                cache.clear();
            }
            cache.insert(path.to_path_buf(), (mtime, text.clone()));
        }
    }
    result
}

fn classify(text: &str) -> String {
    let value = compact(text);
    if value.contains("铁路电子客票") || value.contains("铁路票") {
        "火车票".to_string()
    } else if value.contains("航空运输电子客票行程单") {
        "机票".to_string()
    } else if value.contains("行程校验单") {
        "行程校验单".to_string()
    } else if value.contains("滴滴出行") && value.contains("行程单") {
        "滴滴行程单".to_string()
    } else if value.contains("电子发票") && value.contains("住宿") {
        "住宿发票".to_string()
    } else if value.contains("电子发票") && (value.contains("高速公路") || value.contains("通行费")) {
        // 「电子发票（普通发票）」版式的通行费票据归到高速票，避免与其它电子发票混在一起。
        "高速费".to_string()
    } else if value.contains("电子发票") && is_fuel_invoice(&value) {
        "加油票".to_string()
    } else if value.contains("电子发票") {
        "电子发票".to_string()
    } else if value.contains("登机牌") || value.contains("登机凭证") || value.contains("BOARDINGPASS") {
        "登机凭证".to_string()
    } else if value.contains("出差申请") || (value.contains("出差人") && value.contains("审批")) {
        "出差申请".to_string()
    } else if value.contains("出租汽车")
        || value.contains("出租车")
        || value.contains("出租")
        // 河北（及其他部分省份）出租汽车卷式发票代码固定以 1130 开头，热敏纸 OCR 常把表头认花，
        // 用「含 1130 + 存在 12 位发票代码」兜底。
        || (value.contains("1130") && Regex::new(r"\d{12}").unwrap().is_match(&value))
    {
        "出租车票".to_string()
    } else if value.contains("高速公路")
        || value.contains("通行费")
        || (value.contains("机打发票") && value.contains("入口") && value.contains("出口"))
    {
        "高速费".to_string()
    } else if is_taxi_receipt(&value) {
        "出租车票".to_string()
    } else {
        "未识别".to_string()
    }
}

/// 成品油/加油站类电子发票归为「加油票」。
fn is_fuel_invoice(value: &str) -> bool {
    value.contains("成品油")
        || value.contains("汽油")
        || value.contains("柴油")
        || value.contains("加油站")
}

/// 出租车卷式发票兜底判定（仅在其它类型都不命中时使用）。
/// 热敏纸褪色时 OCR 常把「发票代码/出租汽车」认花，但固定字段组合仍在：
/// 8 位发票号码 + 12~14 位含字母的识别码。
fn is_taxi_receipt(value: &str) -> bool {
    if !Regex::new(r"\d{8}").unwrap().is_match(value) {
        return false;
    }
    Regex::new(r"[0-9A-Z]{12,14}")
        .unwrap()
        .find_iter(value)
        .any(|m| {
            let s = m.as_str();
            s.chars().any(|c| c.is_ascii_alphabetic()) && s.chars().any(|c| c.is_ascii_digit())
        })
}

fn first_cn_date(text: &str) -> String {
    let re = Regex::new(r"(\d{4})年(\d{2})月(\d{2})日").unwrap();
    re.captures(text)
        .map(|caps| format!("{}-{}-{}", &caps[1], &caps[2], &caps[3]))
        .unwrap_or_default()
}

fn last_money(text: &str) -> String {
    let re = Regex::new(r"[￥¥]\s*([0-9]+(?:\.[0-9]+)?)").unwrap();
    if let Some(caps) = re.captures_iter(text).last() {
        if let Ok(value) = caps[1].parse::<f64>() {
            return format!("{value:.2}");
        }
    }
    let re = Regex::new(r"CNY\s*([0-9]+(?:\.[0-9]+)?)").unwrap();
    if let Some(caps) = re.captures_iter(text).last() {
        if let Ok(value) = caps[1].parse::<f64>() {
            return format!("{value:.2}");
        }
    }
    String::new()
}

/// 出租车票金额：优先取带 ¥/￥ 的金额；热敏纸没有货币符号时，取票据靠后的独立两位小数行
/// （例如「81.60 元」「2.40」单位价之后才是最终金额）。排除印厂页脚的「XX万卷」等数字。
fn taxi_amount(text: &str) -> String {
    let money = last_money(text);
    if !money.is_empty() {
        return money;
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^\D{0,6}(\d{1,5}\.\d{2})\D{0,4}$").unwrap());
    let mut amount = String::new();
    for line in text.lines() {
        let value = compact(line);
        if value.is_empty()
            || value.contains('万')
            || value.contains('年')
            || value.contains('月')
            || value.contains('日')
            || value.contains('%')
            || value.to_lowercase().contains("km")
        {
            continue;
        }
        if let Some(caps) = re.captures(&value) {
            if let Ok(number) = caps[1].parse::<f64>() {
                amount = format!("{number:.2}");
            }
        }
    }
    amount
}

fn cn_digit(ch: char) -> Option<i64> {
    match ch {
        '零' | '〇' => Some(0),
        '壹' => Some(1),
        '贰' => Some(2),
        '叁' => Some(3),
        '肆' => Some(4),
        '伍' => Some(5),
        '陆' => Some(6),
        '柒' => Some(7),
        '捌' => Some(8),
        '玖' => Some(9),
        _ => None,
    }
}

/// 把「贰佰伍拾圆整」「肆佰伍拾捌圆壹角陆分」等大写金额换算成「分」。
fn parse_cn_amount(token: &str) -> Option<i64> {
    let mut total: i64 = 0;
    let mut section: i64 = 0;
    let mut number: i64 = 0;
    let mut jiao: i64 = 0;
    let mut fen: i64 = 0;
    let mut has_value = false;
    for ch in token.chars() {
        if let Some(digit) = cn_digit(ch) {
            number = digit;
            has_value = true;
            continue;
        }
        match ch {
            '拾' => {
                section += if number == 0 { 1 } else { number } * 10;
                number = 0;
            }
            '佰' => {
                section += if number == 0 { 1 } else { number } * 100;
                number = 0;
            }
            '仟' => {
                section += if number == 0 { 1 } else { number } * 1000;
                number = 0;
            }
            '万' => {
                total += (section + number) * 10_000;
                section = 0;
                number = 0;
            }
            '亿' => {
                total = (total + section + number) * 100_000_000;
                section = 0;
                number = 0;
            }
            '圆' | '元' => {
                total += section + number;
                section = 0;
                number = 0;
                has_value = true;
            }
            '角' => {
                jiao = number;
                number = 0;
                has_value = true;
            }
            '分' => {
                fen = number;
                number = 0;
                has_value = true;
            }
            '整' => break,
            _ => return None,
        }
    }
    if !has_value {
        return None;
    }
    total += section + number;
    Some(total * 100 + jiao * 10 + fen)
}

fn format_cents(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, (cents % 100).abs())
}

/// 从电子发票文本里取中文大写「价税合计」。它不受 PDF 文本流顺序、¥ 与小数点错位影响，
/// 比在「小写」后抓数字可靠（例如 250.00 被排版重排成 25000..）。
fn uppercase_amount(text: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"[零〇壹贰叁肆伍陆柒捌玖拾佰仟万亿]+[圆元](?:零?[零〇壹贰叁肆伍陆柒捌玖]角)?(?:零?[零〇壹贰叁肆伍陆柒捌玖]分)?整?").unwrap()
    });
    re.find_iter(text)
        .find_map(|found| parse_cn_amount(found.as_str()))
        .map(format_cents)
}

fn iso_date_range(text: &str) -> Option<String> {
    let re = Regex::new(r"\d{4}-\d{2}-\d{2}").unwrap();
    let mut dates: Vec<String> = re.find_iter(text).map(|value| value.as_str().to_string()).collect();
    dates.sort();
    dates.dedup();
    match dates.len() {
        0 => None,
        1 => Some(dates.remove(0)),
        _ => Some(format!("{}~{}", dates.first()?, dates.last()?)),
    }
}

fn invoice_total(text: &str) -> String {
    let re = Regex::new(r"小写\s*[）)]?\s*[￥¥]?\s*([0-9]+(?:\.[0-9]+)?)").unwrap();
    if let Some(caps) = re.captures(text) {
        if let Ok(value) = caps[1].parse::<f64>() {
            return format!("{value:.2}");
        }
    }
    last_money(text)
}

fn invoice_number(text: &str) -> String {
    // 优先取带「发票号码」标签的号码，避免把 20 位电子客票号/银行账号认成发票号。
    let labeled = Regex::new(r"发票号码\s*[:：]?\s*(\d{8,20})").unwrap();
    if let Some(caps) = labeled.captures(text) {
        return caps[1].to_string();
    }
    let re = Regex::new(r"\d{20}").unwrap();
    re.find(text)
        .map(|value| value.as_str().to_string())
        .unwrap_or_default()
}

fn name_from_id_line(text: &str) -> String {
    for line in text.lines() {
        if !line.contains("****") && !line.contains("130427") {
            continue;
        }
        for token in line.split_whitespace() {
            if is_cjk_token(token) {
                return token.to_string();
            }
        }
    }
    String::new()
}

fn name_from_lines(text: &str) -> String {
    const BAD: &[&str] = &[
        "河北", "福建", "国家税务总局", "发票代码", "发票号码", "识别码", "出租汽车", "公司",
        "电话", "车号", "证号", "日期", "上车", "下车", "里程", "等候", "状态", "金额",
        "登机牌", "登机口", "座位号", "客票号", "身份证", "序号", "舱位", "航班号", "出发地",
        "到达地", "姓名", "审批", "详情", "记录", "评论", "系统", "电子", "凭证", "登机", "第",
        "安检", "安检口", "航旅纵横", "电子登机凭证", "值机", "登机牌", "登机口",
    ];
    for line in text.lines() {
        let value = compact(line);
        if is_cjk_token(&value) && !BAD.contains(&value.as_str()) {
            return value;
        }
    }
    String::new()
}

fn station_pair(text: &str) -> (String, String) {
    let chars: Vec<char> = text.chars().collect();
    let mut values = Vec::new();
    for index in 0..chars.len() {
        if chars[index] != '站' {
            continue;
        }
        let mut start = index;
        while start > 0 && is_cjk(chars[start - 1]) && chars[start - 1] != '站' && index - start < 8 {
            start -= 1;
        }
        let value: String = chars[start..=index].iter().collect();
        let value = value
            .trim_start_matches(|ch| matches!(ch, '日' | '开' | '号' | '车' | '票' | '价'))
            .to_string();
        if value.matches('站').count() == 1
            && !value.starts_with('站')
            && value.chars().count() >= 3
            && !values.contains(&value)
        {
            values.push(value);
        }
    }
    if values.len() >= 2 {
        (
            values[0].trim_end_matches('站').to_string(),
            values[1].trim_end_matches('站').to_string(),
        )
    } else {
        (String::new(), String::new())
    }
}

fn flight_route(text: &str, flight: &str) -> (String, String) {
    let lines: Vec<&str> = text.lines().collect();
    let index = lines.iter().position(|line| line.contains(flight));
    let Some(index) = index else {
        return (String::new(), String::new());
    };
    let tokens: Vec<&str> = lines[index].split_whitespace().collect();
    let mut departure = Vec::new();
    for token in tokens {
        if is_cjk_token(token) && !token.contains('航') {
            departure.push(token);
            if departure.len() == 2 {
                break;
            }
        }
    }
    let mut arrival = Vec::new();
    for line in lines.iter().skip(index + 1).take(4) {
        for token in line.split_whitespace() {
            if is_cjk_token(token) && !token.contains('航') {
                arrival.push(token);
                if arrival.len() == 2 {
                    break;
                }
            }
        }
        if arrival.len() == 2 {
            break;
        }
    }
    (departure.join(""), arrival.join(""))
}

fn city_after_label(text: &str, label: &str) -> String {
    const BAD: &[&str] = &[
        "安检", "安检口", "航旅纵横", "电子登机凭证", "值机", "登机牌", "登机口", "姓名", "登机牌", "航班号", "出发地", "到达地", "序号", "身份证",
        "舱位", "登机口", "客票号", "常客卡", "日期", "时间",
    ];
    let lines: Vec<String> = text.lines().map(compact).collect();
    for index in 0..lines.len() {
        if !lines[index].contains(label) {
            continue;
        }
        for candidate in lines.iter().skip(index).take(6) {
            let value = candidate.strip_prefix(label).unwrap_or(candidate).trim();
            // OCR 可能把「到达地：福州」放在同一行，也可能把「出发地：」和「重庆」拆成两行。
            // 去掉标签后残留的冒号再判断，两种排版都能取到城市。
            let value = value
                .trim_start_matches(|ch: char| ch == ':' || ch == '：' || ch == ',' || ch == '，' || ch.is_whitespace())
                .trim();
            if is_cjk_token(value) && !BAD.contains(&value) && !value.contains("安检") {
                return value.to_string();
            }
        }
    }
    String::new()
}

fn parse_text(text: &str) -> DocInfo {
    let value = compact(text);
    let kind = classify(text);
    let mut info = DocInfo {
        kind: kind.clone(),
        simple: matches!(
            kind.as_str(),
            "出租车票" | "出差申请" | "未识别"
        ),
        ..Default::default()
    };
    info.detail = if kind == "未识别" {
        "未识别出对应规则的文件，请手动改名".to_string()
    } else {
        kind.clone()
    };

    match kind.as_str() {
        "火车票" => {
            info.invoice = invoice_number(&value);
            info.date = Regex::new(r"(\d{4})年(\d{2})月(\d{2})日\d{2}:\d{2}开")
                .unwrap()
                .captures(&value)
                .map(|caps| format!("{}-{}-{}", &caps[1], &caps[2], &caps[3]))
                .unwrap_or_else(|| first_cn_date(&value));
            info.vehicle = Regex::new(r"([GDCZTK]\d{1,4})")
                .unwrap()
                .captures(&value)
                .map(|caps| caps[1].to_string())
                .unwrap_or_default();
            info.name = name_from_id_line(text);
            let (from, to) = station_pair(&value);
            info.from = from;
            info.to = to;
            info.amount = last_money(text);
        }
        "机票" => {
            info.invoice = invoice_number(&value);
            info.name = name_from_id_line(text);
            info.date = Regex::new(r"([A-Z]{2}\d{3,4})[A-Z]?(\d{4})年(\d{2})月(\d{2})日")
                .unwrap()
                .captures(&value)
                .map(|caps| format!("{}-{}-{}", &caps[2], &caps[3], &caps[4]))
                .unwrap_or_else(|| first_cn_date(&value));
            info.vehicle = Regex::new(r"(?:^|[^A-Z])([A-Z]{2}\d{3,4})(?:[^0-9]|$)")
                .unwrap()
                .captures(&value)
                .map(|caps| caps[1].to_string())
                .unwrap_or_default();
            let (from, to) = flight_route(text, &info.vehicle);
            info.from = from;
            info.to = to;
            // 用原始文本提取金额，保留空格/换行，避免把 CNY1905.00 后紧跟的票号数字一起吞掉。
            info.amount = last_money(text);
        }
        "行程校验单" => {
            info.name = Regex::new(r"姓名[:：]?([\u4e00-\u9fa5]{2,4})(?:总价|总金额|金额|$)")
                .unwrap()
                .captures(&value)
                .map(|caps| caps[1].to_string())
                .unwrap_or_else(|| name_from_lines(text));
            info.amount = Regex::new(r"总价[:：]?([0-9]+(?:\.[0-9]+)?)")
                .unwrap()
                .captures(&value)
                .and_then(|caps| caps[1].parse::<f64>().ok())
                .map(|value| format!("{value:.2}"))
                .unwrap_or_default();
            if let Some(caps) = Regex::new(
                r"(\d{4}-\d{2}-\d{2})([A-Z]{2}\d{3,4})([\u4e00-\u9fa5]{2,8})/([\u4e00-\u9fa5]{2,8})",
            )
            .unwrap()
            .captures(&value)
            {
                info.date = caps[1].to_string();
                info.vehicle = caps[2].to_string();
                info.from = caps[3].to_string();
                info.to = caps[4].to_string();
            }
        }
        "滴滴行程单" => {
            let range = Regex::new(
                r"行程起止日期[:：]?(\d{4}-\d{2}-\d{2})至(\d{4}-\d{2}-\d{2})",
            )
            .unwrap()
            .captures(&value);
            if let Some(caps) = range {
                info.date = if caps[1] == caps[2] {
                    caps[1].to_string()
                } else {
                    format!("{}~{}", &caps[1], &caps[2])
                };
            }
            info.amount = Regex::new(r"合计([0-9]+(?:\.[0-9]+)?)元")
                .unwrap()
                .captures(&value)
                .and_then(|caps| caps[1].parse::<f64>().ok())
                .map(|value| format!("{value:.2}"))
                .unwrap_or_default();
            info.name = Regex::new(r"手机号[:：]?(\d{11})")
                .unwrap()
                .captures(&value)
                .map(|caps| format!("尾号{}", &caps[1][caps[1].len() - 4..]))
                .unwrap_or_default();
        }
        "电子发票" | "住宿发票" | "加油票" => {
            info.invoice = invoice_number(&value);
            info.date = first_cn_date(&value);
            if let Some(range) = iso_date_range(&value) {
                info.date = range;
            }
            let companies: Vec<String> = Regex::new(
                r"([\u4e00-\u9fa5（）()]{4,40}(?:有限责任公司|有限公司|公司|旅店|酒店|中心))",
            )
            .unwrap()
            .captures_iter(&value)
            .map(|caps| caps[1].to_string())
            .collect();
            info.buyer = companies.first().cloned().unwrap_or_default();
            info.seller = companies.get(1).cloned().unwrap_or_default();
            if info.seller.contains("滴滴") {
                let city = Regex::new(r"^(.{2,6})滴滴").unwrap();
                info.seller = city
                    .captures(&info.seller)
                    .map(|caps| format!("{}滴滴", &caps[1]))
                    .unwrap_or_else(|| "滴滴出行".to_string());
            } else if info.seller.chars().count() > 18 {
                info.seller = info.seller.chars().take(18).collect();
            }
            // 价税合计优先取中文大写金额，避免 PDF 排版/OCR 文本顺序导致小数位错乱（如 250.00→25000）。
            info.amount = uppercase_amount(&value).unwrap_or_else(|| invoice_total(text));
            info.name = name_from_id_line(text);
            if info.kind == "电子发票" && value.contains("住宿") {
                info.kind = "住宿发票".to_string();
            }
        }
        "登机凭证" => {
            const BAD_NAME: &[&str] = &[
                "航班号", "座位号", "日期", "序号", "舱位", "客票号", "身份证", "常客卡",
                "登机口", "登机时间", "安检口", "机场", "凭证", "航旅纵横", "姓名", "乘客",
                "手机号", "电话", "备注", "提示", "二维码", "登机牌", "航班", "时间",
                "中国航信", "航信", "纵横", "航旅", "民航", "公司", "有限", "股份", "科技",
                "信息", "网络", "平台", "服务", "客户", "热线", "网址", "官网", "扫描",
                "关注", "微信", "支付宝", "安全检查", "乘机", "运价", "保险", "行李",
            ];
            info.name = boarding_name(text, BAD_NAME);
            info.vehicle = Regex::new(r"([A-Z]{2}\d{3,4})")
                .unwrap()
                .captures(&value)
                .map(|caps| caps[1].to_string())
                .unwrap_or_default();
            let date_text = value.replace('．', "-").replace('。', "-");
            info.date = Regex::new(r"(\d{4})[一\-](\d{2})[一\-](\d{2})")
                .unwrap()
                .captures(&date_text)
                .map(|caps| format!("{}-{}-{}", &caps[1], &caps[2], &caps[3]))
                .unwrap_or_else(|| first_cn_date(&value));
            info.from = city_after_label(text, "出发地");
            info.to = city_after_label(text, "到达地");
            if info.from.is_empty() {
                info.from = city_after_label(text, "From");
            }
            if info.to.is_empty() {
                info.to = city_after_label(text, "To");
            }
        }
        // 收费公路通行费电子票据：开票日期 8 位、金额在「(小写)」后、入口/出口站可读。
        "高速费" => {
            let labeled = Regex::new(r"(?:票据号码|发票号码)\s*[:：]?\s*(\d{6,20})")
                .unwrap()
                .captures(&value)
                .map(|caps| caps[1].to_string())
                .unwrap_or_default();
            info.invoice = if labeled.is_empty() {
                invoice_number(&value)
            } else {
                labeled
            };
            // 开票日期优先：先 8 位紧凑 20261228，再 2026年12月28日 / 2026-12-28。
            // 最后才退回裸日期（部分票据只有「出口时间」）。
            info.date = Regex::new(r"开票日期[:：]?\s*(\d{4})(\d{2})(\d{2})")
                .unwrap()
                .captures(&value)
                .map(|caps| format!("{}-{}-{}", &caps[1], &caps[2], &caps[3]))
                .or_else(|| {
                    Regex::new(r"开票日期[:：]?\s*(\d{4})[年\-\.](\d{1,2})[月\-\.](\d{1,2})")
                        .unwrap()
                        .captures(&value)
                        .and_then(|caps| {
                            let month = caps[2].parse::<u32>().ok()?;
                            let day = caps[3].parse::<u32>().ok()?;
                            Some(format!("{}-{:02}-{:02}", &caps[1], month, day))
                        })
                })
                .or_else(|| {
                    Regex::new(r"(\d{4})-(\d{2})-(\d{2})")
                        .unwrap()
                        .captures(&value)
                        .map(|caps| format!("{}-{}-{}", &caps[1], &caps[2], &caps[3]))
                })
                .or_else(|| {
                    let value = first_cn_date(&value);
                    (!value.is_empty()).then_some(value)
                })
                .or_else(|| {
                    Regex::new(r"(20\d{2})(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])")
                        .unwrap()
                        .captures(&value)
                        .map(|caps| format!("{}-{}-{}", &caps[1], &caps[2], &caps[3]))
                })
                .unwrap_or_default();
            info.from = Regex::new(r"入口站[:：]?([\u4e00-\u9fa5]{2,12}?站)")
                .unwrap()
                .captures(&value)
                .map(|caps| caps[1].to_string())
                .unwrap_or_default();
            info.to = Regex::new(r"出口站[:：]?([\u4e00-\u9fa5]{2,12}?站)")
                .unwrap()
                .captures(&value)
                .map(|caps| caps[1].to_string())
                .unwrap_or_default();
            info.amount = uppercase_amount(&value).unwrap_or_else(|| invoice_total(text));
        }
        "出租车票" => {
            info.invoice = Regex::new(r"发票号码[:：]?\s*(\d{6,12})")
                .unwrap()
                .captures(&value)
                .map(|caps| caps[1].to_string())
                .unwrap_or_default();
            info.date = Regex::new(r"(\d{4})-(\d{1,2})-(\d{1,2})")
                .unwrap()
                .captures(&value)
                .and_then(|caps| {
                    let month = caps[2].parse::<u32>().ok()?;
                    let day = caps[3].parse::<u32>().ok()?;
                    Some(format!("{}-{:02}-{:02}", &caps[1], month, day))
                })
                .unwrap_or_default();
            info.amount = taxi_amount(text);
            info.vehicle = Regex::new(r"([\u4e00-\u9fa5][A-Z]-?[A-Z0-9]{4,6})")
                .unwrap()
                .captures(&value)
                .map(|caps| caps[1].to_string())
                .unwrap_or_default();
        }
        _ => {}
    }
    info
}

/// 登机牌 OCR 取值：PaddleOCR 常把姓名值输出在「姓名：」上一行（如先「何佳奇」后「姓名：」），
/// 也可能把机场名和标签放同一行。优先看「姓名」标签前后的短中文行，再按行兜底扫描。
fn boarding_name(text: &str, bad: &[&str]) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(compact)
        .filter(|line| !line.is_empty())
        .collect();
    let is_name = |value: &str| -> bool {
        is_cjk_token(value) && !bad.contains(&value) && !value.starts_with("姓名") && !value.contains("凭证")
    };
    for (index, line) in lines.iter().enumerate() {
        if !line.contains("姓名") {
            continue;
        }
        let tail = line
            .strip_prefix("姓名")
            .unwrap_or("")
            .trim_start_matches(|ch: char| ch == ':' || ch == '：' || ch.is_whitespace());
        if is_name(tail) {
            return tail.to_string();
        }
        if let Some(next) = lines.iter().skip(index + 1).take(3).find(|value| is_name(value)) {
            return next.clone();
        }
    }
    for (index, line) in lines.iter().enumerate() {
        if !line.contains("姓名") {
            continue;
        }
        let start = index.saturating_sub(3);
        if let Some(previous) = lines[start..index].iter().rev().find(|value| is_name(value)) {
            return previous.clone();
        }
    }
    lines
        .iter()
        .find(|value| is_name(value))
        .cloned()
        .unwrap_or_default()
}

fn merge_missing_fields(info: &mut DocInfo, other: &DocInfo) {
    if info.kind.is_empty() || info.kind == "未识别" {
        if !other.kind.is_empty() && other.kind != "未识别" {
            info.kind = other.kind.clone();
            info.simple = other.simple;
            info.detail = other.detail.clone();
        }
    }
    for (target, source) in [
        (&mut info.date, &other.date),
        (&mut info.name, &other.name),
        (&mut info.vehicle, &other.vehicle),
        (&mut info.from, &other.from),
        (&mut info.to, &other.to),
        (&mut info.amount, &other.amount),
        (&mut info.seller, &other.seller),
        (&mut info.buyer, &other.buyer),
        (&mut info.invoice, &other.invoice),
    ] {
        if target.is_empty() && !source.is_empty() {
            *target = source.clone();
        }
    }
}

/// 解析 PDF 时分别解析两种文本顺序，再取长补短：干净的内容流文本优先，
/// 布局文本只用来补齐缺失字段（高速费财政票据的日期/票号放在布局文本里最可靠）。
fn parse_pdf_texts(texts: &PdfText) -> DocInfo {
    let primary_text = if texts.all.trim().is_empty() {
        texts.layout.as_str()
    } else {
        texts.all.as_str()
    };
    let mut info = parse_text(primary_text);
    if texts.all.trim().is_empty() || texts.layout.trim().is_empty() {
        return info;
    }
    let layout = parse_text(&texts.layout);
    if (info.kind.is_empty() || info.kind == "未识别")
        && !layout.kind.is_empty()
        && layout.kind != "未识别"
    {
        return layout;
    }
    if info.kind == "高速费" && layout.kind == "高速费" {
        if !layout.date.is_empty() {
            info.date = layout.date;
        }
        if !layout.invoice.is_empty() {
            info.invoice = layout.invoice;
        }
        if info.from.is_empty() {
            info.from = layout.from;
        }
        if info.to.is_empty() {
            info.to = layout.to;
        }
        if info.amount.is_empty() {
            info.amount = layout.amount;
        }
        return info;
    }
    merge_missing_fields(&mut info, &layout);
    info
}

fn parse_pdf_file(dll_path: &Path, path: &Path) -> Option<DocInfo> {
    let texts = extract_pdf_text(dll_path, path)?;
    Some(parse_pdf_texts(&texts))
}

/// 金额统一两位小数（XML/OFD 里常见 "32.0"，保证与其它票据命名一致）。
fn normalize_amount(value: String) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed.parse::<f64>().map(|f| format!("{f:.2}")).unwrap_or_else(|_| trimmed.to_string())
}

fn parse_xml(text: &str) -> Option<DocInfo> {
    let document = Document::parse(text).ok()?;
    let root = document.root_element();
    let text_of = |name: &str| {
        root.descendants()
            .find(|node| node.has_tag_name(name))
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let label = text_of("LabelName").unwrap_or_default();
    let item_names = root
        .descendants()
        .filter(|node| node.has_tag_name("ItemName"))
        .filter_map(|node| node.text())
        .collect::<Vec<_>>()
        .join(" ");
    let seller_name = text_of("SellerName").unwrap_or_default();
    let kind = if label.contains("铁路电子客票") || text_of("TrainNumber").is_some() {
        "火车票".to_string()
    } else if text_of("TotalTax-includedAmount").is_some() {
        let guessed = classify(&format!("电子发票 {} {}", seller_name, item_names));
        if guessed == "未识别" {
            "电子发票".to_string()
        } else {
            guessed
        }
    } else {
        "未识别".to_string()
    };
    let mut info = DocInfo {
        kind: kind.clone(),
        simple: false,
        invoice: text_of("InvoiceNumber")
            .or_else(|| text_of("EIid"))
            .unwrap_or_default(),
        date: text_of("TravelDate")
            .or_else(|| text_of("IssueTime"))
            .unwrap_or_default(),
        name: text_of("NameOfPassenger").unwrap_or_default(),
        vehicle: text_of("TrainNumber").unwrap_or_default(),
        from: text_of("DepartureStation").unwrap_or_default(),
        to: text_of("DestinationStation").unwrap_or_default(),
        // 金额优先取「价税合计/合计」，最后才回退「票价(Fare)」。
        // 机票行程单 XML 中 Fare 只是票价（不含燃油/基金等），用它会得到 660.55 而合计是 910.00。
        amount: normalize_amount(
            text_of("TotalTax-includedAmount")
                .or_else(|| text_of("TotalAmount"))
                .or_else(|| text_of("Fare"))
                .unwrap_or_default(),
        ),
        seller: text_of("SellerName").unwrap_or_default(),
        buyer: text_of("BuyerName").unwrap_or_default(),
        ..Default::default()
    };
    // 与 PDF 解析保持一致的销售方长度截断，避免同一发票 PDF/XML 名称长度不同。
    if info.seller.chars().count() > 18 {
        info.seller = info.seller.chars().take(18).collect();
    }
    info.detail = info.kind.clone();
    Some(info)
}

fn collect_ofd_xml(dir: &Path, text: &mut String, attachment: &mut Option<DocInfo>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_ofd_xml(&path, text, attachment);
            continue;
        }
        let path_text = path.to_string_lossy().replace('/', "\\");
        if !path_text.to_lowercase().ends_with(".xml") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let content = String::from_utf8_lossy(&bytes).to_string();
        if path_text.contains("\\Attachs\\") {
            if let Some(info) = parse_ofd_attachment(&content) {
                *attachment = Some(info);
            }
            continue;
        }
        if path_text.contains("\\Pages\\") || path_text.contains("\\Tpls\\") {
            if let Ok(document) = Document::parse(&content) {
                for node in document
                    .descendants()
                    .filter(|node| node.tag_name().name() == "TextCode")
                {
                    if let Some(value) = node.text() {
                        text.push_str(value);
                        text.push('\n');
                    }
                }
            }
        }
    }
}

fn ofd_parts(path: &Path) -> Option<(String, Option<DocInfo>)> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let temp = std::env::temp_dir().join(format!("mtool-ofd-{stamp}"));
    fs::create_dir_all(&temp).ok()?;
    let file = path.to_string_lossy().to_string();
    let target = temp.to_string_lossy().to_string();
    let status = Command::new("tar")
        .args(["-xf", &file, "-C", &target])
        .creation_flags(0x0800_0000)
        .status()
        .ok()?;
    if !status.success() {
        let _ = fs::remove_dir_all(&temp);
        return None;
    }
    let mut text = String::new();
    let mut attachment = None;
    collect_ofd_xml(&temp.join("Doc_0"), &mut text, &mut attachment);
    let _ = fs::remove_dir_all(&temp);
    Some((text, attachment))
}

fn ofd_text(path: &Path) -> Option<String> {
    ofd_parts(path).map(|(text, _)| text)
}

fn parse_ofd_attachment(text: &str) -> Option<DocInfo> {
    let document = Document::parse(text).ok()?;
    let get = |name: &str| {
        document
            .descendants()
            .find(|node| node.tag_name().name() == name)
            .and_then(|node| node.text())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let flight = get("Flight");
    let train = get("TrainNumber");
    let invoice = get("ElectronicInvoiceAirTransportReceiptNumber")
        .or_else(|| get("InvoiceNumber"));
    let kind = if flight.is_some() {
        "机票"
    } else if train.is_some() {
        "火车票"
    } else if invoice.is_some() {
        "电子发票"
    } else {
        return None;
    };
    let vehicle = flight.or(train).unwrap_or_default();
    Some(DocInfo {
        kind: kind.to_string(),
        date: get("CarrierDate")
            .or_else(|| get("TravelDate"))
            .or_else(|| get("IssueTime"))
            .unwrap_or_default(),
        name: get("PassengerName").unwrap_or_default(),
        vehicle,
        from: compact(&get("DepartureStation").unwrap_or_default()),
        to: compact(&get("DestinationStation").unwrap_or_default()),
        amount: normalize_amount(
            get("TotalAmount")
                .or_else(|| get("Fare"))
                .or_else(|| get("TotalTax-includedAmount"))
                .unwrap_or_default(),
        ),
        seller: get("Carrier")
            .or_else(|| get("SellerName"))
            .unwrap_or_default(),
        buyer: get("BuyerName").unwrap_or_default(),
        invoice: invoice.unwrap_or_default(),
        detail: kind.to_string(),
        simple: false,
    })
}

fn parse_ofd(path: &Path) -> Option<DocInfo> {
    let (text, attachment) = ofd_parts(path)?;
    let mut info = parse_text(&text);
    if let Some(attachment) = attachment {
        info = attachment;
    }
    if info.kind.is_empty() {
        info.kind = "未识别".to_string();
    }
    Some(info)
}

fn detailed_name(info: &DocInfo) -> Option<String> {
    // 滴滴的行程单 / 电子发票（含同名 XML）属于同一笔业务，名称统一为「滴滴_日期_金额」。
    let is_didi = info.kind == "滴滴行程单"
        || info.seller.contains("滴滴")
        || info.name.contains("滴滴");
    if is_didi && !info.date.is_empty() && !info.amount.is_empty() {
        let subtype = if info.kind == "滴滴行程单" { "行程单" } else { "发票" };
        return Some(format!("滴滴_{}_{}_{}", subtype, info.date, info.amount));
    }
    let mut parts = vec![info.kind.clone()];
    match info.kind.as_str() {
        "火车票" => {
            parts.extend([
                info.date.clone(),
                info.name.clone(),
                info.vehicle.clone(),
                route(&info.from, &info.to),
                info.amount.clone(),
            ]);
        }
        "机票" => {
            parts.push("行程单".to_string());
            parts.extend([
                info.date.clone(),
                info.name.clone(),
                info.vehicle.clone(),
                city_route(&info.from, &info.to),
                info.amount.clone(),
            ]);
        }
        "行程校验单" => {
            parts.extend([
                info.date.clone(),
                info.name.clone(),
                info.vehicle.clone(),
                route(&info.from, &info.to),
                info.amount.clone(),
            ]);
        }
        "滴滴行程单" => {
            parts.extend([info.date.clone(), info.name.clone(), info.amount.clone()]);
        }
        "电子发票" => {
            parts.extend([
                info.date.clone(),
                info.seller.clone(),
                info.name.clone(),
                info.amount.clone(),
            ]);
        }
        "住宿发票" | "加油票" => {
            parts.extend([info.date.clone(), info.seller.clone(), info.amount.clone()]);
        }
        "高速费" => {
            parts.extend([
                info.date.clone(),
                route(&info.from, &info.to),
                info.amount.clone(),
            ]);
        }
        "登机凭证" => {
            parts = vec!["机票".to_string(), "登机凭证".to_string()];
            parts.extend([
                info.date.clone(),
                info.name.clone(),
                info.vehicle.clone(),
                city_route(&info.from, &info.to),
            ]);
        }
        _ => return None,
    }
    let parts: Vec<String> = parts
        .into_iter()
        .map(|part| clean_part(&part))
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() < 2 {
        return None;
    }
    Some(parts.join("_"))
}

/// 机场名缩成城市：优先按空格切分，其次常见城市前缀，最后去掉末尾机场专名（2 字）。
fn city_only(name: &str) -> String {
    let value = name.trim();
    if value.is_empty() {
        return String::new();
    }
    if let Some((city, rest)) = value.split_once(' ') {
        if !city.trim().is_empty() && !rest.trim().is_empty() {
            return city.trim().to_string();
        }
    }
    const CITIES: &[&str] = &[
        "乌鲁木齐", "呼和浩特", "哈尔滨", "石家庄", "西双版纳", "鄂尔多斯", "克拉玛依", "张家界",
        "秦皇岛", "张家口", "驻马店", "攀枝花", "景德镇", "连云港", "牡丹江", "佳木斯", "齐齐哈尔",
        "北京", "上海", "天津", "重庆", "广州", "深圳", "成都", "杭州", "南京", "武汉", "西安",
        "昆明", "大连", "青岛", "厦门", "福州", "南宁", "桂林", "贵阳", "兰州", "银川", "西宁",
        "拉萨", "济南", "郑州", "长沙", "合肥", "南昌", "太原", "沈阳", "长春", "宁波", "温州",
        "无锡", "苏州", "常州", "徐州", "烟台", "威海", "珠海", "汕头", "湛江", "海口", "三亚",
        "丽江", "大理", "绵阳", "南充", "宜宾", "遵义", "柳州", "北海", "泉州", "莆田", "赣州",
        "宜昌", "襄阳", "洛阳", "开封", "新乡", "南阳", "包头", "赤峰", "通辽", "运城", "大同",
    ];
    let mut cities: Vec<&str> = CITIES.to_vec();
    cities.sort_by_key(|c| std::cmp::Reverse(c.chars().count()));
    for city in cities {
        if value.starts_with(city) {
            return city.to_string();
        }
    }
    let chars: Vec<char> = value.chars().collect();
    if chars.len() > 2 {
        chars[..chars.len() - 2].iter().collect()
    } else {
        value.to_string()
    }
}

fn city_route(from: &str, to: &str) -> String {
    match (from.is_empty(), to.is_empty()) {
        (true, true) => String::new(),
        (false, true) => city_only(from),
        (true, false) => city_only(to),
        (false, false) => format!("{}-{}", city_only(from), city_only(to)),
    }
}

fn route(from: &str, to: &str) -> String {
    match (from.is_empty(), to.is_empty()) {
        (true, true) => String::new(),
        (false, true) => from.to_string(),
        (true, false) => to.to_string(),
        (false, false) => format!("{from}-{to}"),
    }
}

fn simple_pattern(kind: &str) -> Regex {
    Regex::new(&format!(r"^{}(\d+)$", regex::escape(kind))).unwrap()
}

fn unique_target(dir: &Path, base: &str, ext: &str, old_path: &Path, used: &mut HashSet<String>) -> String {
    let mut suffix = 1usize;
    loop {
        let candidate = if suffix == 1 {
            format!("{base}.{ext}")
        } else {
            format!("{base}_{suffix}.{ext}")
        };
        let target = dir.join(&candidate);
        let key = target.to_string_lossy().to_lowercase();
        if (!target.exists() || target == old_path) && !used.contains(&key) {
            used.insert(key);
            return candidate;
        }
        suffix += 1;
    }
}

pub(crate) fn amount_for_file(app: &AppHandle, path: &Path) -> Option<f64> {
    let ext = file_ext(path);
    let info = if ext == "xml" {
        fs::read_to_string(path).ok().and_then(|text| parse_xml(&text))
    } else if ext == "ofd" {
        parse_ofd(path)
    } else if ext == "pdf" {
        let dll = find_pdfium(app)?;
        parse_pdf_file(&dll, path)
    } else if matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
        // 图片（如出租车票照片）走 OCR 取金额；结果按文件缓存。
        ocr_image(path).ok().map(|text| parse_text(&text))
    } else {
        None
    };
    info.and_then(|value| value.amount.trim().parse::<f64>().ok())
}

fn scan_dir_with_dll(dir: &str, dll_path: &Path) -> Result<Vec<RenameItem>, String> {    let root = PathBuf::from(dir);
    if !root.is_dir() {
        return Err(format!("目录不存在或无法访问：{dir}"));
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(&root)
        .map_err(|error| format!("读取目录失败：{error}"))?
        .flatten()
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = file_ext(&path);
        if !matches!(ext.as_str(), "pdf" | "xml" | "ofd" | "jpg" | "jpeg" | "png") {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_string();
        entries.push((path, name, ext, mtime_of(&metadata)));
    }
    entries.sort_by(|a, b| a.3.cmp(&b.3).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));

    let mut xml_infos = HashMap::new();
    let mut xml_by_invoice: HashMap<String, DocInfo> = HashMap::new();
    for (path, _, ext, _) in &entries {
        if ext != "xml" {
            continue;
        }
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        if let Some(info) = parse_xml(&text) {
            let invoice = info.invoice.trim().to_string();
            if !invoice.is_empty() {
                xml_by_invoice.entry(invoice).or_insert_with(|| info.clone());
            }
            xml_infos.insert(file_stem(path.file_name().and_then(|v| v.to_str()).unwrap_or_default()), info);
        }
    }

    let mut candidates = Vec::new();
    let mut existing_max: HashMap<String, usize> = HashMap::new();
    for (path, name, ext, mtime) in entries {
        let stem = file_stem(&name);
        let is_image = matches!(ext.as_str(), "jpg" | "jpeg" | "png");
        let mut info = if is_image {
            match ocr_image(&path) {
                Ok(text) => parse_text(&text),
                Err(_) => DocInfo {
                    kind: "图片".to_string(),
                    simple: true,
                    ..Default::default()
                },
            }
        } else if ext == "xml" {
            xml_infos.get(&stem).cloned().unwrap_or_default()
        } else if ext == "ofd" {
            parse_ofd(&path).unwrap_or_default()
        } else {
            // PDF 的类型、发票号等只由 PDF 自身内容决定，不再用「同主名的 XML」覆盖。
            // 否则改名后 PDF 与 XML 主名相同会反过来改变 PDF 命名，导致改名不幂等、反复要求改名。
            let mut parsed = parse_pdf_file(dll_path, &path).unwrap_or_default();
            // 用「同发票号码」的 XML 结构化字段校正金额/日期/销售方/购买方（PDF 文本金额常解析不稳）。
            let invoice_key = parsed.invoice.trim().to_string();
            if !invoice_key.is_empty() {
                if let Some(xml_info) = xml_by_invoice.get(&invoice_key) {
                    if parsed.kind.is_empty() || parsed.kind == "未识别" || parsed.simple {
                        if !xml_info.kind.is_empty() {
                            parsed.kind = xml_info.kind.clone();
                            parsed.simple = xml_info.simple;
                        }
                    }
                    if !xml_info.date.is_empty() {
                        parsed.date = xml_info.date.clone();
                    }
                    if !xml_info.seller.is_empty() {
                        parsed.seller = xml_info.seller.clone();
                    }
                    if !xml_info.buyer.is_empty() {
                        parsed.buyer = xml_info.buyer.clone();
                    }
                    if !xml_info.amount.is_empty() {
                        parsed.amount = xml_info.amount.clone();
                    }
                    if parsed.name.is_empty() && !xml_info.name.is_empty() {
                        parsed.name = xml_info.name.clone();
                    }
                }
            }
            if parsed.kind.is_empty() || parsed.kind == "未识别" || (parsed.kind == "登机凭证" && parsed.name.is_empty()) {
                if let Some(text) = ocr_pdf_page_cached(dll_path, &path) {
                    let ocr_info = parse_text(&text);
                    if !ocr_info.kind.is_empty() {
                        parsed = ocr_info;
                    }
                }
            }
            parsed
        };
        if info.kind.is_empty() {
            info.kind = "未识别".to_string();
        }
        if info.simple {
            let pattern = simple_pattern(&info.kind);
            if pattern.is_match(&stem) {
                continue;
            }
            let max = pattern
                .captures(&stem)
                .and_then(|caps| caps[1].parse::<usize>().ok())
                .unwrap_or(0);
            let current = existing_max.entry(info.kind.clone()).or_insert(0);
            *current = (*current).max(max);
        }
        candidates.push(Candidate {
            old_path: path,
            old_name: name,
            ext,
            mtime,
            is_image,
            info,
        });
    }

    // 同一张发票的 PDF 与 XML 共用同一个基准名（以 PDF 的描述名为准）。
    // 发票号码是可靠配对键：PDF 文本与 XML 中都能取到同一号码。
    let mut invoice_groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, candidate) in candidates.iter().enumerate() {
        let invoice = candidate.info.invoice.trim();
        if invoice.is_empty() || candidate.info.simple || candidate.info.kind == "未识别" {
            continue;
        }
        invoice_groups
            .entry(invoice.to_string())
            .or_default()
            .push(idx);
    }
    let mut forced_base: HashMap<usize, String> = HashMap::new();
    for members in invoice_groups.values() {
        if members.len() < 2 {
            continue;
        }
        let exts: HashSet<&str> = members.iter().map(|&i| candidates[i].ext.as_str()).collect();
        if exts.len() < 2 {
            continue;
        }
        let mut ordered = members.clone();
        ordered.sort_by_key(|&i| match candidates[i].ext.as_str() {
            "pdf" => 0,
            "ofd" => 1,
            "xml" => 2,
            _ => 3,
        });
        let mut base = None;
        for &i in &ordered {
            if let Some(value) = detailed_name(&candidates[i].info) {
                base = Some(value);
                break;
            }
        }
        let Some(base) = base else {
            continue;
        };
        for &i in members {
            forced_base.insert(i, base.clone());
        }
    }

    let mut hash_owner: HashMap<String, String> = HashMap::new();
    let mut used_targets = HashSet::new();
    let mut result = Vec::new();
    let mut simple_index: HashMap<String, usize> = HashMap::new();
    for (idx, candidate) in candidates.into_iter().enumerate() {
        let mut new_name = String::new();
        let mut status = "ready".to_string();
        let mut detail = candidate.info.detail.clone();
        if candidate.info.kind == "未识别" {
            status = "manual".to_string();
            if detail.is_empty() {
                detail = "未识别到文件类型".to_string();
            }
        } else if candidate.info.simple {
            if candidate.info.kind == "出租车票"
                && !(candidate.info.date.is_empty() && candidate.info.amount.is_empty())
            {
                let mut parts = vec!["出租车票".to_string()];
                if !candidate.info.date.is_empty() {
                    parts.push(candidate.info.date.clone());
                }
                if !candidate.info.amount.is_empty() {
                    parts.push(candidate.info.amount.clone());
                }
                let base = parts.join("_");
                new_name = unique_target(&root, &base, &candidate.ext, &candidate.old_path, &mut used_targets);
                if new_name == candidate.old_name {
                    status = "same".to_string();
                }
            } else {
                let current = simple_index.entry(candidate.info.kind.clone()).or_insert_with(|| {
                    existing_max.get(&candidate.info.kind).copied().unwrap_or(0)
                });
                *current += 1;
                new_name = format!("{}{}.{}", candidate.info.kind, current, candidate.ext);
                status = "ocr".to_string();
            }
        } else if let Some(base) = forced_base.get(&idx) {
            new_name = unique_target(&root, base, &candidate.ext, &candidate.old_path, &mut used_targets);
            if new_name == candidate.old_name {
                status = "same".to_string();
            }
        } else if let Some(base) = detailed_name(&candidate.info) {
            new_name = unique_target(&root, &base, &candidate.ext, &candidate.old_path, &mut used_targets);
            if new_name == candidate.old_name {
                status = "same".to_string();
            }
        } else {
            status = "manual".to_string();
        }

        if let Some(hash) = hash_file(&candidate.old_path) {
            if let Some(first) = hash_owner.get(&hash) {
                if first != &candidate.old_name {
                    status = "duplicate".to_string();
                    detail = format!("内容与 {} 相同", first);
                }
            } else {
                hash_owner.insert(hash, candidate.old_name.clone());
            }
        }

        result.push(RenameItem {
            old_path: candidate.old_path.to_string_lossy().to_string(),
            old_name: candidate.old_name,
            new_name,
            kind: candidate.info.kind,
            detail,
            status,
            is_image: candidate.is_image,
            mtime: candidate.mtime,
        });
    }
    Ok(result)
}

fn scan_dir(app: &AppHandle, dir: &str) -> Result<Vec<RenameItem>, String> {
    let dll = find_pdfium(app).ok_or_else(|| "找不到 pdfium.dll".to_string())?;
    scan_dir_with_dll(dir, &dll)
}

#[tauri::command]
pub async fn rename_scan(app: AppHandle, dir: String) -> Result<Vec<RenameItem>, String> {
    tauri::async_runtime::spawn_blocking(move || scan_dir(&app, &dir))
        .await
        .map_err(|error| format!("改名扫描失败：{error}"))?
}

/// 只读取同目录的 XML（很小，纯文本解析），用于按发票号给单个文件找配对与校正字段。
fn collect_xml_infos(parent: &Path) -> (HashMap<String, DocInfo>, Vec<(PathBuf, DocInfo)>) {
    let mut by_invoice: HashMap<String, DocInfo> = HashMap::new();
    let mut all: Vec<(PathBuf, DocInfo)> = Vec::new();
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || file_ext(&path) != "xml" {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if let Some(info) = parse_xml(&text) {
                let invoice = info.invoice.trim().to_string();
                if !invoice.is_empty() {
                    by_invoice.entry(invoice).or_insert_with(|| info.clone());
                }
                all.push((path, info));
            }
        }
    }
    (by_invoice, all)
}

/// 只解析单个文件（PDF 提文本 / 图片 OCR / XML / OFD），并用同目录 XML 按发票号校正。
fn parse_single_info(
    dll_path: Option<&Path>,
    path: &Path,
    ext: &str,
    xml_by_invoice: &HashMap<String, DocInfo>,
) -> DocInfo {
    let is_image = matches!(ext, "jpg" | "jpeg" | "png");
    let mut info = if is_image {
        match ocr_image(path) {
            Ok(text) => parse_text(&text),
            Err(_) => DocInfo {
                kind: "图片".to_string(),
                simple: true,
                ..Default::default()
            },
        }
    } else if ext == "xml" {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| parse_xml(&text))
            .unwrap_or_default()
    } else if ext == "ofd" {
        parse_ofd(path).unwrap_or_default()
    } else {
        let mut parsed = dll_path
            .and_then(|dll| parse_pdf_file(dll, path))
            .unwrap_or_default();
        let invoice_key = parsed.invoice.trim().to_string();
        if !invoice_key.is_empty() {
            if let Some(xml_info) = xml_by_invoice.get(&invoice_key) {
                if parsed.kind.is_empty() || parsed.kind == "未识别" || parsed.simple {
                    if !xml_info.kind.is_empty() {
                        parsed.kind = xml_info.kind.clone();
                        parsed.simple = xml_info.simple;
                    }
                }
                if !xml_info.date.is_empty() {
                    parsed.date = xml_info.date.clone();
                }
                if !xml_info.seller.is_empty() {
                    parsed.seller = xml_info.seller.clone();
                }
                if !xml_info.buyer.is_empty() {
                    parsed.buyer = xml_info.buyer.clone();
                }
                if !xml_info.amount.is_empty() {
                    parsed.amount = xml_info.amount.clone();
                }
                if parsed.name.is_empty() && !xml_info.name.is_empty() {
                    parsed.name = xml_info.name.clone();
                }
            }
        }
        if parsed.kind.is_empty()
            || parsed.kind == "未识别"
            || (parsed.kind == "登机凭证" && parsed.name.is_empty())
        {
            if let Some(dll) = dll_path {
                if let Some(text) = ocr_pdf_page_cached(dll, path) {
                    let ocr_info = parse_text(&text);
                    if !ocr_info.kind.is_empty() {
                        parsed = ocr_info;
                    }
                }
            }
        }
        parsed
    };
    if info.kind.is_empty() {
        info.kind = "未识别".to_string();
    }
    info
}

/// 读取同目录的 OFD，用于 XML 识别时反向匹配同一张发票的 OFD 兄弟。
fn collect_ofd_infos(parent: &Path) -> Vec<(PathBuf, DocInfo)> {
    let mut all = Vec::new();
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || file_ext(&path) != "ofd" {
                continue;
            }
            if let Some(info) = parse_ofd(&path) {
                all.push((path, info));
            }
        }
    }
    all
}

fn suggest_for_file_inner(path: &str, dll_path: Option<&Path>) -> Result<RenameSuggest, String> {
    let file = PathBuf::from(path);
    if !file.is_file() {
        return Err("文件不存在或无法访问".to_string());
    }
    let ext = file_ext(&file);
    if !matches!(ext.as_str(), "pdf" | "xml" | "ofd" | "jpg" | "jpeg" | "png") {
        return Ok(RenameSuggest {
            new_name: String::new(),
            kind: String::new(),
            status: "manual".to_string(),
            detail: "该文件类型不支持智能改名".to_string(),
            group: vec![path.to_string()],
        });
    }
    let parent = file.parent().ok_or_else(|| "文件路径无效".to_string())?;
    let (xml_by_invoice, xml_all) = collect_xml_infos(parent);
    let info = parse_single_info(dll_path, &file, &ext, &xml_by_invoice);
    let target_key = path.replace('/', "\\").to_lowercase();
    let mut group = vec![path.to_string()];
    let invoice = info.invoice.trim().to_string();
    if !invoice.is_empty() {
        for (xml_path, xml_info) in &xml_all {
            if xml_info.invoice.trim() == invoice {
                let value = xml_path.to_string_lossy().to_string();
                if value.replace('/', "\\").to_lowercase() != target_key {
                    group.push(value);
                }
            }
        }
    }
    // OFD 与 XML 属于同一张发票时必须同名：
    // - OFD：以 OFD 自己的描述名称为准，同发票 XML 一起改名（与批量扫描一致）；
    // - XML：同目录若有同发票的 OFD，则改用 OFD 的名称，避免 XML 被识别成通用「电子发票」名。
    let mut canonical_base: Option<String> = None;
    if ext == "ofd" {
        canonical_base = detailed_name(&info);
        if canonical_base.is_none() && !invoice.is_empty() {
            for (_, xml_info) in &xml_all {
                if xml_info.invoice.trim() == invoice {
                    if let Some(base) = detailed_name(xml_info) {
                        canonical_base = Some(base);
                        break;
                    }
                }
            }
        }
    } else if ext == "xml" && !invoice.is_empty() {
        for (ofd_path, ofd_info) in collect_ofd_infos(parent) {
            if ofd_info.invoice.trim() != invoice {
                continue;
            }
            let value = ofd_path.to_string_lossy().to_string();
            let key = value.replace('/', "\\").to_lowercase();
            if key != target_key && !group.iter().any(|item| item.replace('/', "\\").to_lowercase() == key) {
                group.push(value);
            }
            if canonical_base.is_none() {
                canonical_base = detailed_name(&ofd_info);
            }
        }
    }
    let current_name = file
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_string();
    let current_stem = file_stem(&current_name);

    if info.kind == "未识别" {
        return Ok(RenameSuggest {
            new_name: String::new(),
            kind: info.kind,
            status: "manual".to_string(),
            detail: format!(
                "未识别出对应规则的文件「{current_name}」，请手动改名，或联系作者添加识别模板。"
            ),
            group,
        });
    }

    if info.simple {
        if info.kind == "出租车票" && !(info.date.is_empty() && info.amount.is_empty()) {
            let mut parts = vec!["出租车票".to_string()];
            if !info.date.is_empty() {
                parts.push(info.date.clone());
            }
            if !info.amount.is_empty() {
                parts.push(info.amount.clone());
            }
            let new_name = format!("{}.{}", parts.join("_"), ext);
            let status = if new_name == current_name { "same" } else { "ready" };
            return Ok(RenameSuggest {
                new_name,
                kind: info.kind,
                status: status.to_string(),
                detail: info.detail,
                group,
            });
        }
        let pattern = simple_pattern(&info.kind);
        let new_name = if pattern.is_match(&current_stem) {
            current_name.clone()
        } else {
            let mut max = 0usize;
            if let Ok(entries) = fs::read_dir(parent) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if let Some(caps) = pattern.captures(&name) {
                        if let Ok(value) = caps[1].parse::<usize>() {
                            max = max.max(value);
                        }
                    }
                }
            }
            format!("{}{}.{}", info.kind, max + 1, ext)
        };
        let status = if new_name == current_name { "same" } else { "ready" };
        return Ok(RenameSuggest {
            new_name,
            kind: info.kind,
            status: status.to_string(),
            detail: info.detail,
            group,
        });
    }

    let Some(base) = canonical_base.or_else(|| detailed_name(&info)) else {
        return Ok(RenameSuggest {
            new_name: String::new(),
            kind: info.kind,
            status: "manual".to_string(),
            detail: format!(
                "未识别出对应规则的文件「{current_name}」，请手动改名，或联系作者添加识别模板。"
            ),
            group,
        });
    };
    let new_name = format!("{base}.{ext}");
    let status = if new_name == current_name { "same" } else { "ready" };
    Ok(RenameSuggest {
        new_name,
        kind: info.kind,
        status: status.to_string(),
        detail: info.detail,
        group,
    })
}

fn suggest_for_file(app: &AppHandle, path: &str) -> Result<RenameSuggest, String> {
    let dll = if file_ext(Path::new(path)) == "pdf" {
        Some(find_pdfium(app).ok_or_else(|| "找不到 pdfium.dll".to_string())?)
    } else {
        None
    };
    suggest_for_file_inner(path, dll.as_deref())
}

#[tauri::command]
pub async fn rename_suggest(app: AppHandle, path: String) -> Result<RenameSuggest, String> {
    tauri::async_runtime::spawn_blocking(move || suggest_for_file(&app, &path))
        .await
        .map_err(|error| format!("智能识别失败：{error}"))?
}

/// 保存前查重：返回目录里已存在、且不是本次改名源文件的目标文件名。
#[tauri::command]
pub fn rename_check(dir: String, old_paths: Vec<String>, names: Vec<String>) -> Vec<String> {
    let root = PathBuf::from(&dir);
    let olds: HashSet<String> = old_paths
        .iter()
        .map(|value| value.replace('/', "\\").to_lowercase())
        .collect();
    let mut conflicts = Vec::new();
    for name in names {
        let target = root.join(&name);
        let key = target.to_string_lossy().replace('/', "\\").to_lowercase();
        if !olds.contains(&key) && target.exists() {
            conflicts.push(name);
        }
    }
    conflicts
}

#[tauri::command]
pub async fn preview_file(app: AppHandle, path: String) -> Result<PreviewData, String> {
    tauri::async_runtime::spawn_blocking(move || preview_file_sync(&app, path))
        .await
        .map_err(|error| format!("预览失败：{error}"))?
}

fn preview_file_sync(app: &AppHandle, path: String) -> Result<PreviewData, String> {
    let path = PathBuf::from(path);
    if !path.is_file() {
        return Err("文件不存在或无法访问".to_string());
    }
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_string();
    let ext = file_ext(&path);
    if ext == "pdf" {
        let dll = find_pdfium(app).ok_or_else(|| "找不到 pdfium.dll".to_string())?;
        let mtime = fs::metadata(&path).ok().map(|meta| mtime_of(&meta)).unwrap_or(0);
        if let Some(cached) = cached_preview(&path, mtime) {
            return Ok(PreviewData {
                kind: "pdf".to_string(),
                name,
                data_url: Some(cached),
                text: None,
            });
        }
        let data_url = render_pdf_preview_data_url(&dll, &path)?;
        store_preview(&path, mtime, &data_url);
        return Ok(PreviewData {
            kind: "pdf".to_string(),
            name,
            data_url: Some(data_url),
            text: None,
        });
    }
    if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp" | "gif" | "webp") {
        let bytes = fs::read(&path).map_err(|error| format!("读取图片失败：{error}"))?;
        let mime = match ext.as_str() {
            "png" => "image/png",
            "gif" => "image/gif",
            "bmp" => "image/bmp",
            "webp" => "image/webp",
            _ => "image/jpeg",
        };
        return Ok(PreviewData {
            kind: "image".to_string(),
            name,
            data_url: Some(format!("data:{mime};base64,{}", BASE64.encode(bytes))),
            text: None,
        });
    }
    if matches!(
        ext.as_str(),
        "txt" | "csv" | "log" | "json" | "md" | "ini" | "yaml" | "yml"
    ) {
        let bytes = fs::read(&path).map_err(|error| format!("读取文本失败：{error}"))?;
        let text = String::from_utf8_lossy(&bytes);
        return Ok(PreviewData {
            kind: "text".to_string(),
            name,
            data_url: None,
            text: Some(text.chars().take(200_000).collect()),
        });
    }
    if ext == "xml" {
        let text = fs::read_to_string(&path).map_err(|error| format!("读取 XML 失败：{error}"))?;
        return Ok(PreviewData {
            kind: "text".to_string(),
            name,
            data_url: None,
            text: Some(text.chars().take(200_000).collect()),
        });
    }
    if ext == "ofd" {
        let mut preview = String::new();
        if let Some(info) = parse_ofd(&path) {
            for (label, value) in [
                ("类型", info.kind),
                ("日期", info.date),
                ("姓名", info.name),
                ("航班/车次", info.vehicle),
                ("出发", info.from),
                ("到达", info.to),
                ("金额", info.amount),
            ] {
                if !value.is_empty() {
                    preview.push_str(&format!("{label}：{value}\n"));
                }
            }
        }
        if let Some(text) = ofd_text(&path) {
            if !text.trim().is_empty() {
                preview.push_str("\n");
                preview.push_str(&text);
            }
        }
        return Ok(PreviewData {
            kind: "text".to_string(),
            name,
            data_url: None,
            text: Some(preview.chars().take(200_000).collect()),
        });
    }
    Err(format!("暂不支持预览 .{ext} 文件"))
}

#[tauri::command]
pub fn rename_apply(
    state: State<'_, AppState>,
    items: Vec<RenameApplyItem>,
) -> Result<RenameResult, String> {
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for item in items {
        let old_path = PathBuf::from(&item.old_path);
        let Some(parent) = old_path.parent() else {
            failed.push(RenameFailure {
                path: item.old_path,
                name: item.new_name,
                reason: "原文件路径无效".to_string(),
            });
            continue;
        };
        if !old_path.is_file() {
            failed.push(RenameFailure {
                path: item.old_path,
                name: item.new_name,
                reason: "原文件不存在".to_string(),
            });
            continue;
        }
        let new_name = clean_part(&item.new_name);
        if new_name.is_empty() || Path::new(&new_name).file_name().and_then(|v| v.to_str()) != Some(new_name.as_str()) {
            failed.push(RenameFailure {
                path: item.old_path,
                name: item.new_name,
                reason: "新文件名无效".to_string(),
            });
            continue;
        }
        let target = parent.join(&new_name);
        if target != old_path && target.exists() {
            failed.push(RenameFailure {
                path: item.old_path,
                name: new_name,
                reason: "目标文件已存在".to_string(),
            });
            continue;
        }
        match fs::rename(&old_path, &target) {
            Ok(()) => {
                remap_ocr_caches(&old_path, &target);
                crate::cmds::print::remap_file_caches(&old_path, &target);
                write_log(&state, "INFO", &format!("改名：{} -> {}", old_path.to_string_lossy(), new_name));
                ok.push(new_name);
            }
            Err(error) => failed.push(RenameFailure {
                path: item.old_path,
                name: new_name,
                reason: format!("改名失败：{error}"),
            }),
        }
    }
    Ok(RenameResult { ok, failed })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uppercase_chinese_amount() {
        assert_eq!(parse_cn_amount("贰佰伍拾圆整"), Some(25000));
        assert_eq!(parse_cn_amount("肆佰伍拾捌圆壹角陆分"), Some(45816));
        assert_eq!(parse_cn_amount("壹仟叁佰伍拾圆整"), Some(135000));
        assert_eq!(parse_cn_amount("壹拾肆圆整"), Some(1400));
        assert_eq!(parse_cn_amount("柒拾柒圆贰角壹分"), Some(7721));
        assert_eq!(parse_cn_amount("壹佰零叁圆玖角整"), Some(10390));
        assert_eq!(
            uppercase_amount("价税合计（大写）贰佰伍拾圆整（小写）¥25000.."),
            Some("250.00".to_string())
        );
    }

    #[test]
    fn fuel_invoice_uses_total_and_fuel_kind() {
        let text = "电子发票（普通发票）\n发票号码：27357200000011609252\n开票日期：2027年01月01日\n销\n售\n方\n名称：莆田市兴拓科技有限公司北岸莆禧加油站\n价税合计（大写）\n（小写）\n贰佰伍拾圆整 ¥250.00\n成品油\n*汽油*92号汽油 92号 升 32.216495 6.86725664 221.24 13% 28.76\n交易时间：2026-12-28 21:19:14";
        let info = parse_text(text);
        assert_eq!(info.kind, "加油票");
        assert_eq!(info.amount, "250.00");
        assert!(info.date == "2026-12-28" || info.date == "2027-01-01");
        assert!(info.invoice.ends_with("609252"));
    }

    #[test]
    fn broken_layout_total_does_not_override_clean_total() {
        let texts = PdfText {
            all: "电子发票（普通发票）\n发票号码：27357200000011609252\n成品油 *汽油*92号汽油\n贰佰伍拾圆整 ¥250.00\n交易时间：2026-12-28 21:19:14".to_string(),
            layout: "电子发票（普通发票） 成品油 *汽油*92号汽油 价税合计（大写） 贰佰伍拾圆整 （小写） ¥ 2 5 0 0 0 . . 合计 ¥ 2 2 1 2 4".to_string(),
        };
        let info = parse_pdf_texts(&texts);
        assert_eq!(info.kind, "加油票");
        assert_eq!(info.amount, "250.00");
    }

    #[test]
    fn taxi_amount_without_currency_symbol() {
        let ocr = "发票代码：113002334010\n发票号码：43672396\n识别码：D8WUUYH4L742\n出租汽车\n期：\n2026-12-30\n车：\n17:09\n浙：\n2.40\n里程：\n33.3km\n候发票\n90:07.00\n81.60 π\n额：\n";
        let info = parse_text(ocr);
        assert_eq!(info.kind, "出租车票");
        assert_eq!(info.date, "2026-12-30");
        assert_eq!(info.amount, "81.60");
    }

    #[test]
    fn flight_total_uses_full_number() {
        let text = "电子发票（航空运输电子客票行程单） 发票号码:26948731111088279865 马桂全 131002********1010 CNY 1573.39 CNY 128.44 CNY 1905.00 7312457868024 北京大兴 厦门航空 MF1043 2026年11月07日";
        let info = parse_text(text);
        assert_eq!(info.kind, "机票");
        assert_eq!(info.amount, "1905.00");
    }

    #[test]
    fn boarding_pass_name_and_destination() {
        let text = "航旅纵横\n电子登机凭证\nUmetrip.com\n坐飞机就用航旅纵横APP\n登机牌\nBOARDING PASS\n中国航信\nTravelSky\n何佳奇\n姓名：\n航班号\nMF8488\n出发地：\n重庆\n到达地：福州\nName\nHEJIAQI\nFlight\nFrom\nCKG\nTo\nFOC\n舱位：\nClass\nZ\n航班日期：\nDate\n2026-06-23\n序号：\nBD NO\n2\n安检口：T3A-DC43\n机场安全检查\n安检验讫\n登机口\nG15\n登机时间\n10:25\n座位号\n51C\nGate\nBD Time\nSeat\n客票号：\nETKT\n7312452814537\n身份证：\nNI\n130427***********1916\n常客卡：\nC/MF6707175764\n打开航旅纵横App，扫码查看\n乘机凭证\n第1页/共1页\n";
        let info = parse_text(text);
        assert_eq!(info.kind, "登机凭证");
        assert_eq!(info.name, "何佳奇");
        assert_eq!(info.from, "重庆");
        assert_eq!(info.to, "福州");
        assert_eq!(info.vehicle, "MF8488");
        assert_eq!(info.date, "2026-06-23");
        assert_eq!(
            detailed_name(&info).unwrap(),
            "机票_登机凭证_2026-06-23_何佳奇_MF8488_重庆-福州"
        );
    }

}
