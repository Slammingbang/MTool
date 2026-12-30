use crate::cmds::rename::{find_pdfium, pdfium_from_path};
use crate::state::{write_log, AppState};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use image::ImageFormat;
use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use pdfium_render::prelude::PdfRenderConfig;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::{AppHandle, Emitter, State};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ConvertEngineStatus {
    pub word: bool,
    pub excel: bool,
    pub powerpoint: bool,
    pub office: bool,
    pub pdfium: bool,
}

fn office_candidates(name: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let exe = format!("{name}.EXE");
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(base) = std::env::var(key) {
            let office = PathBuf::from(base).join("Microsoft Office");
            for version in ["Office16", "Office15", "Office14"] {
                candidates.push(office.join("root").join(version).join(&exe));
                candidates.push(office.join(version).join(&exe));
            }
        }
    }
    candidates
}

fn find_office_exe(name: &str) -> Option<PathBuf> {
    for candidate in office_candidates(name) {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in path.split(';') {
            if dir.trim().is_empty() {
                continue;
            }
            let candidate = PathBuf::from(dir).join(format!("{name}.exe"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[tauri::command]
pub fn convert_engine_status(app: AppHandle) -> ConvertEngineStatus {
    let word = find_office_exe("WINWORD").is_some();
    let excel = find_office_exe("EXCEL").is_some();
    let powerpoint = find_office_exe("POWERPNT").is_some();
    ConvertEngineStatus {
        word,
        excel,
        powerpoint,
        office: word || excel || powerpoint,
        pdfium: find_pdfium(&app).is_some(),
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProbeItem {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub is_file: bool,
}

#[tauri::command]
pub fn convert_probe(paths: Vec<String>) -> Vec<ProbeItem> {    paths
        .into_iter()
        .map(|path| {
            let file = PathBuf::from(&path);
            let name = file
                .file_name()
                .and_then(OsStr::to_str)
                .map(str::to_string)
                .unwrap_or_else(|| path.clone());
            match fs::metadata(&file) {
                Ok(meta) => ProbeItem {
                    path,
                    name,
                    size: meta.len(),
                    is_file: meta.is_file(),
                },
                Err(_) => ProbeItem {
                    path,
                    name,
                    size: 0,
                    is_file: false,
                },
            }
        })
        .collect()
}

#[tauri::command]
pub fn convert_ensure_dir(path: String) -> Result<(), String> {
    fs::create_dir_all(Path::new(&path)).map_err(|error| format!("创建目录失败：{error}"))
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConvertOptions {
    #[serde(default)]
    pub image_format: Option<String>,
    #[serde(default)]
    pub dpi: Option<u32>,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ConvertResult {
    pub input: String,
    pub ok: bool,
    pub reason: Option<String>,
    pub outputs: Vec<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ConvertReport {
    pub results: Vec<ConvertResult>,
    pub ok_count: usize,
    pub fail_count: usize,
}

fn summarize(results: Vec<ConvertResult>) -> ConvertReport {
    let ok = results.iter().filter(|item| item.ok).count();
    let fail = results.len() - ok;
    ConvertReport {
        results,
        ok_count: ok,
        fail_count: fail,
    }
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .and_then(OsStr::to_str)
        .filter(|value| !value.is_empty())
        .unwrap_or("output")
        .to_string()
}

fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(OsStr::to_str)
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn unique_path(dir: &Path, stem: &str, ext: &str, overwrite: bool) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if overwrite || !first.exists() {
        return first;
    }
    let mut index = 1;
    loop {
        let candidate = dir.join(format!("{stem} ({index}).{ext}"));
        if !candidate.exists() || index > 9999 {
            return candidate;
        }
        index += 1;
    }
}

fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn ps_encode(script: &str) -> String {
    let utf16: Vec<u16> = script.encode_utf16().collect();
    let mut bytes = Vec::with_capacity(utf16.len() * 2);
    for unit in utf16 {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    BASE64.encode(bytes)
}

fn xml_unescape(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn clean_ps_error(stderr: &str) -> String {
    let text = stderr.trim();
    if text.is_empty() {
        return String::new();
    }
    for marker in ["<S S=\"Error\">", "<S S=\"error\">"] {
        if let Some(start) = text.find(marker) {
            let rest = &text[start + marker.len()..];
            if let Some(end) = rest.find("</S>") {
                return xml_unescape(&rest[..end]).trim().to_string();
            }
        }
    }
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("#< CLIXML") && !line.starts_with("<Objs"))
        .last()
        .unwrap_or(text)
        .to_string()
}

fn office_body(kind: &str, src: &str, dst: &str) -> String {
    let src = ps_quote(src);
    let dst = ps_quote(dst);
    match kind {
        "word" => format!(
            "$app=New-Object -ComObject Word.Application\n\
$app.Visible=$false; $app.DisplayAlerts=0\n\
try {{ $doc=$app.Documents.Open({src},$false,$true); $doc.ExportAsFixedFormat({dst},17); $doc.Close(0) }} finally {{ $app.Quit() }}"
        ),
        "pdf2word" => format!(
            "$app=New-Object -ComObject Word.Application\n\
$app.Visible=$false; $app.DisplayAlerts=0\n\
try {{ $doc=$app.Documents.Open({src},$false,$true); $doc.SaveAs2({dst},16); $doc.Close(0) }} finally {{ $app.Quit() }}"
        ),
        "excel" => format!(
            "$app=New-Object -ComObject Excel.Application\n\
$app.Visible=$false; $app.DisplayAlerts=$false\n\
try {{ $wb=$app.Workbooks.Open({src},0,$true); $wb.ExportAsFixedFormat(0,{dst}); $wb.Close($false) }} finally {{ $app.Quit() }}"
        ),
        "ppt" => format!(
            "$app=New-Object -ComObject PowerPoint.Application\n\
try {{ $pres=$app.Presentations.Open({src},$true,$false,$false); $pres.SaveAs({dst},32); $pres.Close() }} finally {{ $app.Quit() }}"
        ),
        _ => String::new(),
    }
}

fn run_office_bridge(kind: &str, src: &Path, dst: &Path) -> Result<(), String> {
    let (exe_name, missing) = match kind {
        "word" | "pdf2word" => ("WINWORD", "未检测到 Microsoft Word，无法转换"),
        "excel" => ("EXCEL", "未检测到 Microsoft Excel，无法转换"),
        "ppt" => ("POWERPNT", "未检测到 Microsoft PowerPoint，无法转换"),
        _ => return Err("不支持的转换类型".to_string()),
    };
    if find_office_exe(exe_name).is_none() {
        return Err(missing.to_string());
    }
    let body = office_body(kind, &src.to_string_lossy(), &dst.to_string_lossy());
    if body.is_empty() {
        return Err("不支持的转换类型".to_string());
    }
    let script = format!(
        "$ErrorActionPreference='Stop'\n$ProgressPreference='SilentlyContinue'\ntry {{\n{body}\nWrite-Output 'OK'\n}} catch {{ [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}"
    );
    let encoded = ps_encode(&script);
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("启动 Office 转换进程失败：{error}"))?;
    if !output.status.success() {
        let message = clean_ps_error(&String::from_utf8_lossy(&output.stderr));
        return Err(if message.is_empty() {
            format!("Office 转换失败（退出码 {}）", output.status.code().unwrap_or(-1))
        } else {
            message
        });
    }
    match fs::metadata(dst) {
        Ok(meta) if meta.len() > 0 => Ok(()),
        _ => Err("转换未生成有效文件（源文件可能受密码保护或格式不受支持）".to_string()),
    }
}

fn do_office2pdf(input: &Path, out_dir: &Path, overwrite: bool) -> Result<Vec<String>, String> {
    let kind = match ext_lower(input).as_str() {
        "doc" | "docx" | "docm" | "rtf" | "txt" | "odt" => "word",
        "xls" | "xlsx" | "xlsm" | "csv" | "ods" => "excel",
        "ppt" | "pptx" | "pptm" | "odp" => "ppt",
        other => return Err(if other.is_empty() { "缺少文件扩展名".to_string() } else { format!("不支持的文档格式：.{other}") }),
    };
    let dst = unique_path(out_dir, &stem_of(input), "pdf", overwrite);
    run_office_bridge(kind, input, &dst)?;
    Ok(vec![dst.to_string_lossy().to_string()])
}

fn do_pdf2docx(input: &Path, out_dir: &Path, overwrite: bool) -> Result<Vec<String>, String> {
    let dst = unique_path(out_dir, &stem_of(input), "docx", overwrite);
    run_office_bridge("pdf2word", input, &dst)?;
    Ok(vec![dst.to_string_lossy().to_string()])
}

fn do_pdf2img(
    dll: &Path,
    input: &Path,
    out_dir: &Path,
    options: &ConvertOptions,
) -> Result<Vec<String>, String> {
    let ext = match options.image_format.as_deref() {
        Some("jpg") | Some("jpeg") => "jpg",
        _ => "png",
    };
    let image_format = if ext == "jpg" {
        ImageFormat::Jpeg
    } else {
        ImageFormat::Png
    };
    let dpi = options.dpi.unwrap_or(300).clamp(72, 600);
    let pdfium = pdfium_from_path(dll)?;
    let document = pdfium
        .load_pdf_from_file(input, None)
        .map_err(|error| format!("打开 PDF 失败：{error}"))?;
    let stem = stem_of(input);
    let mut outputs = Vec::new();
    for (index, page) in document.pages().iter().enumerate() {
        let width_pt = page.width().value;
        let target = ((width_pt / 72.0) * dpi as f32).round().max(120.0) as i32;
        let config = PdfRenderConfig::new().set_target_width(target);
        let bitmap = page
            .render_with_config(&config)
            .map_err(|error| format!("渲染第 {} 页失败：{error}", index + 1))?;
        let picture = bitmap
            .as_image()
            .map_err(|error| format!("转换第 {} 页图像失败：{error}", index + 1))?;
        let dst = unique_path(out_dir, &format!("{stem}-{}", index + 1), ext, options.overwrite);
        picture
            .save_with_format(&dst, image_format)
            .map_err(|error| format!("保存第 {} 页图片失败：{error}", index + 1))?;
        outputs.push(dst.to_string_lossy().to_string());
    }
    if outputs.is_empty() {
        return Err("PDF 没有可转换的页面".to_string());
    }
    Ok(outputs)
}

fn do_pdf2txt(
    dll: &Path,
    input: &Path,
    out_dir: &Path,
    overwrite: bool,
) -> Result<Vec<String>, String> {
    let pdfium = pdfium_from_path(dll)?;
    let document = pdfium
        .load_pdf_from_file(input, None)
        .map_err(|error| format!("打开 PDF 失败：{error}"))?;
    let mut text = String::new();
    for page in document.pages().iter() {
        if let Ok(content) = page.text() {
            text.push_str(&content.all());
            text.push('\n');
        }
    }
    let dst = unique_path(out_dir, &stem_of(input), "txt", overwrite);
    fs::write(&dst, text.as_bytes()).map_err(|error| format!("写入文本失败：{error}"))?;
    Ok(vec![dst.to_string_lossy().to_string()])
}

fn decode_image_to_jpeg(path: &Path) -> Result<(i64, i64, Vec<u8>), String> {
    let name = path.file_name().and_then(OsStr::to_str).unwrap_or("");
    let picture = image::open(path).map_err(|error| format!("读取图片「{name}」失败：{error}"))?;
    let rgb = picture.to_rgb8();
    let (width, height) = rgb.dimensions();
    let mut buffer: Vec<u8> = Vec::new();
    {
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buffer, 90);
        encoder
            .encode_image(&rgb)
            .map_err(|error| format!("编码图片「{name}」失败：{error}"))?;
    }
    Ok((width as i64, height as i64, buffer))
}

fn build_image_pdf(pages: &[(i64, i64, Vec<u8>)], dst: &Path) -> Result<(), String> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for (width, height, data) in pages.iter() {
        let image_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => Object::Integer(*width),
                "Height" => Object::Integer(*height),
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => Object::Integer(8),
                "Filter" => "DCTDecode"
            },
            data.clone(),
        ));
        let content = format!("q {width} 0 0 {height} 0 0 cm /Im0 Do Q");
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        let page_id = doc.new_object_id();
        doc.objects.insert(
            page_id,
            Object::Dictionary(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => Object::Array(vec![
                    Object::Integer(0),
                    Object::Integer(0),
                    Object::Integer(*width),
                    Object::Integer(*height)
                ]),
                "Resources" => Object::Dictionary(dictionary! {
                    "XObject" => Object::Dictionary(dictionary! { "Im0" => image_id })
                }),
                "Contents" => content_id
            }),
        );
        kids.push(page_id.into());
    }
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => Object::Array(kids),
            "Count" => Object::Integer(pages.len() as i64)
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    doc.save(dst).map_err(|error| format!("保存 PDF 失败：{error}"))?;
    Ok(())
}

fn run_img2pdf(
    app: &AppHandle,
    inputs: &[String],
    out_dir: &Path,
    options: &ConvertOptions,
) -> ConvertReport {
    let total = inputs.len();
    let mut results: Vec<ConvertResult> = Vec::with_capacity(total);
    let mut decoded: Vec<(i64, i64, Vec<u8>)> = Vec::new();
    let mut ok_indexes: Vec<usize> = Vec::new();
    for (index, path_str) in inputs.iter().enumerate() {
        let input = PathBuf::from(path_str);
        let name = input
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or(path_str)
            .to_string();
        let _ = app.emit(
            "convert-progress",
            serde_json::json!({"index": index, "total": total, "name": name, "ok": serde_json::Value::Null}),
        );
        if !input.is_file() {
            results.push(ConvertResult {
                input: path_str.clone(),
                ok: false,
                reason: Some("文件不存在或已被移动".to_string()),
                outputs: Vec::new(),
            });
            let _ = app.emit(
                "convert-progress",
                serde_json::json!({"index": index + 1, "total": total, "name": name, "ok": false}),
            );
            continue;
        }
        match decode_image_to_jpeg(&input) {
            Ok(page) => {
                decoded.push(page);
                ok_indexes.push(results.len());
                results.push(ConvertResult {
                    input: path_str.clone(),
                    ok: true,
                    reason: None,
                    outputs: Vec::new(),
                });
            }
            Err(reason) => {
                results.push(ConvertResult {
                    input: path_str.clone(),
                    ok: false,
                    reason: Some(reason),
                    outputs: Vec::new(),
                });
                let _ = app.emit(
                    "convert-progress",
                    serde_json::json!({"index": index + 1, "total": total, "name": name, "ok": false}),
                );
            }
        }
    }
    if !decoded.is_empty() {
        let stem = inputs
            .first()
            .map(|path| stem_of(Path::new(path)))
            .unwrap_or_else(|| "图片".to_string());
        let merged_stem = if inputs.len() > 1 {
            format!("{stem} 等{}张", inputs.len())
        } else {
            stem
        };
        let dst = unique_path(out_dir, &merged_stem, "pdf", options.overwrite);
        match build_image_pdf(&decoded, &dst) {
            Ok(()) => {
                let out_str = dst.to_string_lossy().to_string();
                for idx in ok_indexes {
                    results[idx].outputs = vec![out_str.clone()];
                }
            }
            Err(reason) => {
                for idx in ok_indexes {
                    results[idx].ok = false;
                    results[idx].reason = Some(reason.clone());
                }
            }
        }
    }
    for (index, path_str) in inputs.iter().enumerate() {
        if index < results.len() && results[index].ok && results[index].outputs.is_empty() {
            continue;
        }
        let name = Path::new(path_str)
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or(path_str)
            .to_string();
        let ok = results.get(index).map(|item| item.ok).unwrap_or(false);
        let _ = app.emit(
            "convert-progress",
            serde_json::json!({"index": index + 1, "total": total, "name": name, "ok": ok}),
        );
    }
    summarize(results)
}

fn run_convert(
    app: AppHandle,
    operation: &str,
    inputs: &[String],
    out_dir: &Path,
    options: &ConvertOptions,
    pdfium: Option<&Path>,
) -> ConvertReport {
    if operation == "img2pdf" {
        return run_img2pdf(&app, inputs, out_dir, options);
    }
    let total = inputs.len();
    let mut results: Vec<ConvertResult> = Vec::with_capacity(total);
    for (index, path_str) in inputs.iter().enumerate() {
        let input = PathBuf::from(path_str);
        let name = input
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or(path_str)
            .to_string();
        let _ = app.emit(
            "convert-progress",
            serde_json::json!({"index": index, "total": total, "name": name, "ok": serde_json::Value::Null}),
        );
        let outcome: Result<Vec<String>, String> = if !input.is_file() {
            Err("文件不存在或已被移动".to_string())
        } else {
            match operation {
                "office2pdf" => do_office2pdf(&input, out_dir, options.overwrite),
                "pdf2docx" => do_pdf2docx(&input, out_dir, options.overwrite),
                "pdf2img" => match pdfium {
                    Some(dll) => do_pdf2img(dll, &input, out_dir, options),
                    None => Err("找不到 pdfium.dll，无法处理 PDF".to_string()),
                },
                "pdf2txt" => match pdfium {
                    Some(dll) => do_pdf2txt(dll, &input, out_dir, options.overwrite),
                    None => Err("找不到 pdfium.dll，无法处理 PDF".to_string()),
                },
                other => Err(format!("未知转换类型：{other}")),
            }
        };
        match outcome {
            Ok(outputs) => {
                let ok = !outputs.is_empty();
                results.push(ConvertResult {
                    input: path_str.clone(),
                    ok,
                    reason: if ok { None } else { Some("未生成任何文件".to_string()) },
                    outputs,
                });
                let _ = app.emit(
                    "convert-progress",
                    serde_json::json!({"index": index + 1, "total": total, "name": name, "ok": ok}),
                );
            }
            Err(reason) => {
                results.push(ConvertResult {
                    input: path_str.clone(),
                    ok: false,
                    reason: Some(reason),
                    outputs: Vec::new(),
                });
                let _ = app.emit(
                    "convert-progress",
                    serde_json::json!({"index": index + 1, "total": total, "name": name, "ok": false}),
                );
            }
        }
    }
    summarize(results)
}

#[tauri::command]
pub async fn convert_run(
    app: AppHandle,
    state: State<'_, AppState>,
    operation: String,
    inputs: Vec<String>,
    output_dir: String,
    options: Option<ConvertOptions>,
) -> Result<ConvertReport, String> {
    if inputs.is_empty() {
        return Err("请先添加要转换的文件".to_string());
    }
    if output_dir.trim().is_empty() {
        return Err("请选择输出目录".to_string());
    }
    let out_dir = PathBuf::from(output_dir.trim());
    fs::create_dir_all(&out_dir).map_err(|error| format!("创建输出目录失败：{error}"))?;
    let pdfium_dll = find_pdfium(&app);
    let opts = options.unwrap_or_default();
    write_log(
        &state,
        "INFO",
        &format!(
            "开始转换：{} 个文件，操作={}，输出={}",
            inputs.len(),
            operation,
            out_dir.to_string_lossy()
        ),
    );
    let app_for_task = app.clone();
    let report = tauri::async_runtime::spawn_blocking(move || {
        run_convert(
            app_for_task,
            &operation,
            &inputs,
            &out_dir,
            &opts,
            pdfium_dll.as_deref(),
        )
    })
    .await
    .map_err(|error| format!("转换任务失败：{error}"))?;
    write_log(
        &state,
        "INFO",
        &format!(
            "转换完成：成功 {} / 失败 {}",
            report.ok_count, report.fail_count
        ),
    );
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    fn manifest_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join("mtool-convert-test");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    /// 用一张红色小图生成一个只有一页图片的 PDF，作为自包含的测试素材。
    fn sample_image_pdf(dir: &Path) -> PathBuf {
        let png = dir.join("pixel.png");
        let img = image::RgbImage::from_pixel(40, 30, image::Rgb([200, 10, 10]));
        img.save_with_format(&png, ImageFormat::Png).unwrap();
        let decoded = decode_image_to_jpeg(&png).unwrap();
        let out = dir.join("image.pdf");
        let _ = fs::remove_file(&out);
        build_image_pdf(&[decoded], &out).unwrap();
        out
    }

    #[test]
    fn builds_valid_image_pdf() {
        let dir = temp_dir();
        let out = sample_image_pdf(&dir);
        let bytes = fs::read(&out).unwrap();
        assert!(bytes.len() > 500);
        assert_eq!(&bytes[..5], b"%PDF-");
        let dll = manifest_dir().join("bin").join("pdfium.dll");
        if dll.is_file() {
            // 能被 pdfium 重新打开并渲染，说明生成的 PDF 结构合法。
            let pdfium = pdfium_from_path(&dll).unwrap();
            let doc = pdfium.load_pdf_from_file(&out, None).unwrap();
            assert_eq!(doc.pages().len(), 1);
            let page = doc.pages().first().unwrap();
            page.render_with_config(&PdfRenderConfig::new().set_target_width(40))
                .unwrap();
        }
    }

    #[test]
    fn pdf_to_image_and_text() {
        let dll = manifest_dir().join("bin").join("pdfium.dll");
        if !dll.is_file() {
            return;
        }
        let dir = temp_dir();
        let pdf = sample_image_pdf(&dir);
        let opts = ConvertOptions {
            image_format: Some("png".to_string()),
            dpi: Some(120),
            overwrite: true,
        };
        let images = do_pdf2img(&dll, &pdf, &dir, &opts).unwrap();
        assert!(!images.is_empty());
        // 纯图片 PDF 的文字为空，这里只验证不报错且产出文件。
        let text = do_pdf2txt(&dll, &pdf, &dir, true).unwrap();
        assert!(fs::metadata(&text[0]).is_ok());
    }

    #[test]
    fn office_bridge_roundtrip() {
        if find_office_exe("WINWORD").is_none() {
            return;
        }
        let dir = temp_dir();
        let docx = dir.join("input.docx");
        let _ = fs::remove_file(&docx);
        let docx_str = docx.to_string_lossy().to_string();
        let create = format!(
            "$app=New-Object -ComObject Word.Application\n$app.Visible=$false; $app.DisplayAlerts=0\ntry {{ $d=$app.Documents.Add(); $d.Content.Text='MTool 测试 test 123'; $d.SaveAs2({},16); $d.Close(0) }} finally {{ $app.Quit() }}",
            ps_quote(&docx_str)
        );
        let encoded = ps_encode(&create);
        let status = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                &encoded,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert!(status.status.success());
        assert!(docx.is_file());
        let pdf_out = do_office2pdf(&docx, &dir, true).unwrap();
        assert!(fs::metadata(&pdf_out[0]).unwrap().len() > 0);
        let docx_out = do_pdf2docx(Path::new(&pdf_out[0]), &dir, false).unwrap();
        assert!(fs::metadata(&docx_out[0]).unwrap().len() > 0);
    }
}
