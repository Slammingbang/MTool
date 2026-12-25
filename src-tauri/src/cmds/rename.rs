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
use std::sync::OnceLock;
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

fn find_pdfium(app: &AppHandle) -> Option<PathBuf> {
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

fn pdfium_from_path(dll_path: &Path) -> Result<&'static Pdfium, String> {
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

fn extract_pdf_text(dll_path: &Path, path: &Path) -> Option<String> {
    let pdfium = pdfium_from_path(dll_path).ok()?;
    let document = pdfium.load_pdf_from_file(path, None).ok()?;
    let mut parts = Vec::new();
    for page in document.pages().iter().take(3) {
        if let Ok(text) = page.text() {
            let all = text.all();
            let segmented = text_from_segments(&text);
            let value = match (all.trim().is_empty(), segmented.trim().is_empty()) {
                (true, true) => String::new(),
                (true, false) => segmented,
                (false, true) => all,
                (false, false) => format!("{all}\n{segmented}"),
            };
            if !value.trim().is_empty() {
                parts.push(value);
            }
        }
    }
    let result = parts.join("\n");
    if result.trim().is_empty() {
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
    let target = std::env::temp_dir().join(format!("mtool-rename-{stamp}.png"));
    image
        .save_with_format(&target, image::ImageFormat::Png)
        .map_err(|error| format!("保存 PDF 临时图片失败：{error}"))?;
    Ok(target)
}

fn ocr_image(path: &Path) -> Result<String, String> {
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
    } else if value.contains("电子发票") {
        "电子发票".to_string()
    } else if value.contains("登机牌") || value.contains("登机凭证") || value.contains("BOARDINGPASS") {
        "登机凭证".to_string()
    } else if value.contains("出差申请") || (value.contains("出差人") && value.contains("审批")) {
        "出差申请".to_string()
    } else if value.contains("出租汽车") || value.contains("出租车") {
        "出租车票".to_string()
    } else if value.contains("高速公路")
        || value.contains("通行费")
        || (value.contains("机打发票") && value.contains("入口") && value.contains("出口"))
    {
        "高速通行费发票".to_string()
    } else {
        "未识别".to_string()
    }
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
    let re = Regex::new(r"小写[）)]?[￥¥]?([0-9]+(?:\.[0-9]+)?)").unwrap();
    if let Some(caps) = re.captures(text) {
        if let Ok(value) = caps[1].parse::<f64>() {
            return format!("{value:.2}");
        }
    }
    last_money(text)
}

fn invoice_number(text: &str) -> String {
    let re = Regex::new(r"\d{20}").unwrap();
    if let Some(value) = re.find(text) {
        return value.as_str().to_string();
    }
    let re = Regex::new(r"发票号码[:：]?(\d{8,20})").unwrap();
    re.captures(text)
        .map(|caps| caps[1].to_string())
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
        "安检", "安检口",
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
        "安检", "安检口", "姓名", "登机牌", "航班号", "出发地", "到达地", "序号", "身份证",
        "舱位", "登机口", "客票号", "常客卡", "日期", "时间",
    ];
    let lines: Vec<String> = text.lines().map(compact).collect();
    for index in 0..lines.len() {
        if !lines[index].contains(label) {
            continue;
        }
        for candidate in lines.iter().skip(index).take(6) {
            let value = candidate.strip_prefix(label).unwrap_or(candidate).trim();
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
            "出租车票" | "高速通行费发票" | "出差申请" | "未识别"
        ),
        ..Default::default()
    };
    info.detail = if kind == "未识别" {
        value.chars().take(120).collect()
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
            info.amount = last_money(&value);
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
            info.amount = last_money(&value);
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
        "电子发票" | "住宿发票" => {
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
            info.amount = invoice_total(&value);
            info.name = name_from_id_line(text);
            if info.kind == "电子发票" && value.contains("住宿") {
                info.kind = "住宿发票".to_string();
            }
        }
        "登机凭证" => {
            info.name = name_from_lines(text);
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
        _ => {}
    }
    info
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
    let kind = if label.contains("铁路电子客票") || text_of("TrainNumber").is_some() {
        "火车票"
    } else if text_of("TotalTax-includedAmount").is_some() {
        "电子发票"
    } else {
        "未识别"
    };
    let mut info = DocInfo {
        kind: kind.to_string(),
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
        amount: text_of("Fare")
            .or_else(|| text_of("TotalTax-includedAmount"))
            .unwrap_or_default(),
        seller: text_of("SellerName").unwrap_or_default(),
        buyer: text_of("BuyerName").unwrap_or_default(),
        ..Default::default()
    };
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
        amount: get("TotalAmount")
            .or_else(|| get("Fare"))
            .or_else(|| get("TotalTax-includedAmount"))
            .unwrap_or_default(),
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
    let mut parts = vec![info.kind.clone()];
    match info.kind.as_str() {
        "火车票" | "机票" => {
            parts.extend([
                info.date.clone(),
                info.name.clone(),
                info.vehicle.clone(),
                route(&info.from, &info.to),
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
        "住宿发票" => {
            parts.extend([info.date.clone(), info.seller.clone(), info.amount.clone()]);
        }
        "登机凭证" => {
            parts.extend([
                info.date.clone(),
                info.name.clone(),
                info.vehicle.clone(),
                route(&info.from, &info.to),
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
        let text = extract_pdf_text(&dll, path)?;
        Some(parse_text(&text))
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
    for (path, _, ext, _) in &entries {
        if ext != "xml" {
            continue;
        }
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        if let Some(info) = parse_xml(&text) {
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
            let mut value = xml_infos.get(&stem).cloned();
            if value.is_none() {
                let text = extract_pdf_text(dll_path, &path);
                value = text.map(|text| parse_text(&text));
            }
            let mut parsed = value.unwrap_or_default();
            if parsed.kind.is_empty() || parsed.kind == "未识别" || parsed.kind == "登机凭证" && parsed.name.is_empty() {
                if let Ok(image_path) = render_pdf_page(dll_path, &path) {
                    if let Ok(text) = ocr_image(&image_path) {
                        let ocr_info = parse_text(&text);
                        if !ocr_info.kind.is_empty() {
                            parsed = ocr_info;
                        }
                    }
                    let _ = fs::remove_file(image_path);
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

    let mut hash_owner: HashMap<String, String> = HashMap::new();
    let mut used_targets = HashSet::new();
    let mut result = Vec::new();
    let mut simple_index: HashMap<String, usize> = HashMap::new();
    for candidate in candidates {
        let mut new_name = String::new();
        let mut status = "ready".to_string();
        let mut detail = candidate.info.detail.clone();
        if candidate.info.kind == "未识别" {
            status = "manual".to_string();
            if detail.is_empty() {
                detail = "未识别到文件类型".to_string();
            }
        } else if candidate.info.simple {
            let current = simple_index.entry(candidate.info.kind.clone()).or_insert_with(|| {
                existing_max.get(&candidate.info.kind).copied().unwrap_or(0)
            });
            *current += 1;
            new_name = format!("{}{}.{}", candidate.info.kind, current, candidate.ext);
            status = "ocr".to_string();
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

#[tauri::command]
pub fn preview_file(app: AppHandle, path: String) -> Result<PreviewData, String> {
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
        let dll = find_pdfium(&app).ok_or_else(|| "找不到 pdfium.dll".to_string())?;
        let image_path = render_pdf_page(&dll, &path)?;
        let bytes = fs::read(&image_path).map_err(|error| format!("读取预览图失败：{error}"))?;
        let _ = fs::remove_file(&image_path);
        return Ok(PreviewData {
            kind: "pdf".to_string(),
            name,
            data_url: Some(format!("data:image/png;base64,{}", BASE64.encode(bytes))),
            text: None,
        });
    }
    if matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
        let bytes = fs::read(&path).map_err(|error| format!("读取图片失败：{error}"))?;
        let mime = if ext == "png" { "image/png" } else { "image/jpeg" };
        return Ok(PreviewData {
            kind: "image".to_string(),
            name,
            data_url: Some(format!("data:{mime};base64,{}", BASE64.encode(bytes))),
            text: None,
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
