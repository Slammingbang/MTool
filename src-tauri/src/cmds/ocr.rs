use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rapidocr_core::config::{InferenceOptions, PipelineConfig, RapidOcrConfig};
use rapidocr_core::RapidOcr;
use tauri::Manager;

static OCR_BASE: OnceLock<PathBuf> = OnceLock::new();
static OCR_ENGINE: OnceLock<Mutex<Option<RapidOcr>>> = OnceLock::new();

/// 启动时定位资源目录并设置 onnxruntime.dll 路径（load-dynamic 需要）。
pub fn init(app: &tauri::AppHandle) {
    let base = resolve_base(app);
    let dll = base.join("onnxruntime.dll");
    if dll.is_file() {
        if std::env::var_os("ORT_DYLIB_PATH").is_none() {
            std::env::set_var("ORT_DYLIB_PATH", &dll);
        }
        eprintln!("[ocr] onnxruntime = {}", dll.display());
    } else {
        eprintln!("[ocr] 缺少 onnxruntime.dll，将回退系统 OCR：{}", dll.display());
    }
    let _ = OCR_BASE.set(base);
}

fn resolve_base(app: &tauri::AppHandle) -> PathBuf {
    // 开发模式：源码目录 bin/ 下就有；发布模式：资源目录 bin/。
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bin");
    if dev.join("onnxruntime.dll").is_file() {
        return dev;
    }
    if let Ok(dir) = app.path().resource_dir() {
        return dir.join("bin");
    }
    dev
}

/// 资源齐全才启用 PaddleOCR，否则由调用方回退系统 OCR。
pub fn available() -> bool {
    OCR_BASE
        .get()
        .map(|base| {
            base.join("onnxruntime.dll").is_file() && base.join("ocr-models").is_dir()
        })
        .unwrap_or(false)
}

pub fn ocr_text(path: &Path) -> Result<String, String> {
    let base = OCR_BASE.get().ok_or_else(|| "OCR 未初始化".to_string())?;
    let cell = OCR_ENGINE.get_or_init(|| Mutex::new(None));
    let mut guard = cell.lock().map_err(|_| "OCR 引擎锁失败".to_string())?;
    if guard.is_none() {
        let cfg = RapidOcrConfig::ppocr_v6_small(base.join("ocr-models"))
            .with_pipeline(PipelineConfig::without_cls())
            .with_inference_options(
                InferenceOptions::new()
                    .with_intra_threads(std::thread::available_parallelism().map(|v| v.get()).unwrap_or(4))
                    .with_inter_threads(1)
                    .with_parallel_execution(true),
            );
        let engine =
            RapidOcr::from_config(cfg).map_err(|error| format!("OCR 引擎初始化失败：{error}"))?;
        *guard = Some(engine);
    }
    let engine = guard.as_mut().unwrap();
    // 先缩放（长边 <= 2000），大图直接进检测会很慢。
    let image = image::open(path).map_err(|error| format!("读取图片失败：{error}"))?.to_rgb8();
    let (width, height) = image.dimensions();
    let longest = width.max(height);
    let input = if longest > 1600 {
        let ratio = 1600.0 / longest as f32;
        let nw = ((width as f32) * ratio).max(1.0) as u32;
        let nh = ((height as f32) * ratio).max(1.0) as u32;
        image::imageops::resize(&image, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let output = engine
        .run_image(&input)
        .map_err(|error| format!("OCR 识别失败：{error}"))?;
    let mut text = String::new();
    for line in output.lines {
        let value = line.text.trim();
        if value.is_empty() {
            continue;
        }
        text.push_str(value);
        text.push('\n');
    }
    Ok(text)
}
/// 测试用：直接指定资源基目录（不依赖 AppHandle）。
#[cfg(test)]
pub(crate) fn init_for_test(base: std::path::PathBuf) {
    let dll = base.join("onnxruntime.dll");
    if dll.is_file() && std::env::var_os("ORT_DYLIB_PATH").is_none() {
        std::env::set_var("ORT_DYLIB_PATH", &dll);
    }
    let _ = OCR_BASE.set(base);
}