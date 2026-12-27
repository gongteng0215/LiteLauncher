//! Background Windows clipboard history engine (text, URL, code, color, image)
//! with `GetClipboardSequenceNumber` low-CPU polling, SHA-256 deduplication,
//! F4 selection suppression guard, and copy/paste-back support.

use std::{
    borrow::Cow,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

use crate::db::Database;

/// Global suppression counter/flag so internal clipboard operations (F4 selection capture
/// and our own paste-back writes) do not pollute or re-capture clipboard history.
static SUPPRESS_CAPTURE: AtomicBool = AtomicBool::new(false);

pub struct ClipboardSuppressGuard;

impl Drop for ClipboardSuppressGuard {
    fn drop(&mut self) {
        SUPPRESS_CAPTURE.store(false, Ordering::SeqCst);
    }
}

pub fn suppress_capture() -> ClipboardSuppressGuard {
    SUPPRESS_CAPTURE.store(true, Ordering::SeqCst);
    ClipboardSuppressGuard
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardEntry {
    pub id: i64,
    /// "text" | "url" | "code" | "color" | "image"
    pub kind: String,
    pub content: String,
    pub preview: String,
    pub image_width: i32,
    pub image_height: i32,
    pub char_count: i32,
    pub pinned: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub thumbnail_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardStatus {
    pub paused: bool,
    pub total_count: usize,
    pub pinned_count: usize,
    pub shortcut: Option<String>,
}

pub struct ClipboardService {
    db: Arc<Database>,
    images_dir: PathBuf,
    paused: Arc<AtomicBool>,
}

impl ClipboardService {
    pub fn new(db: Arc<Database>, app_data_dir: &Path) -> Self {
        let images_dir = app_data_dir.join("clipboard-images");
        let _ = fs::create_dir_all(&images_dir);
        let initial_paused = db
            .get_setting("clipboard_paused")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        Self {
            db,
            images_dir,
            paused: Arc::new(AtomicBool::new(initial_paused)),
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
        let _ = self
            .db
            .set_setting("clipboard_paused", if paused { "1" } else { "0" });
    }

    pub fn spawn_watcher(&self, app: AppHandle) {
        let db = Arc::clone(&self.db);
        let images_dir = self.images_dir.clone();
        let paused = Arc::clone(&self.paused);

        std::thread::spawn(move || {
            let mut last_seq = current_clipboard_seq();
            loop {
                std::thread::sleep(Duration::from_millis(450));
                if paused.load(Ordering::SeqCst) || SUPPRESS_CAPTURE.load(Ordering::SeqCst) {
                    last_seq = current_clipboard_seq();
                    continue;
                }
                let seq = current_clipboard_seq();
                if seq == last_seq {
                    continue;
                }
                last_seq = seq;

                // Small settle delay so source app finishes releasing clipboard.
                std::thread::sleep(Duration::from_millis(30));
                if SUPPRESS_CAPTURE.load(Ordering::SeqCst) {
                    last_seq = current_clipboard_seq();
                    continue;
                }

                if capture_current_clipboard(&db, &images_dir) {
                    let removed_paths = db.clipboard_prune(220);
                    for p in removed_paths {
                        let _ = fs::remove_file(p);
                    }
                    let _ = app.emit("clipboard:updated", ());
                }
            }
        });
    }

    pub fn list(
        &self,
        query: Option<&str>,
        kind: Option<&str>,
        pinned_only: bool,
        limit: usize,
    ) -> Vec<ClipboardEntry> {
        let mut items = self
            .db
            .clipboard_list(query.unwrap_or(""), kind.unwrap_or("all"), pinned_only, limit);
        for item in &mut items {
            if item.kind == "image" {
                item.thumbnail_data_url = load_image_data_url(&item.content);
            }
        }
        items
    }

    pub fn counts(&self) -> (usize, usize) {
        self.db.clipboard_counts()
    }

    pub fn copy_entry(&self, id: i64) -> Result<ClipboardEntry, String> {
        let entry = self
            .db
            .clipboard_get(id)
            .ok_or_else(|| "剪贴板记录不存在".to_string())?;
        let _guard = suppress_capture();
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        if entry.kind == "image" {
            let png_bytes = fs::read(&entry.content)
                .map_err(|e| format!("读取剪贴板图片失败: {}", e))?;
            let (rgba, w, h) = decode_png_rgba(&png_bytes)?;
            cb.set_image(arboard::ImageData {
                width: w,
                height: h,
                bytes: Cow::Owned(rgba),
            })
            .map_err(|e| e.to_string())?;
        } else {
            cb.set_text(entry.content.clone())
                .map_err(|e| e.to_string())?;
        }
        self.db.clipboard_touch(id);
        // Keep guard active briefly so watcher loop skips the bumped sequence number.
        std::thread::sleep(Duration::from_millis(80));
        Ok(entry)
    }

    pub fn toggle_pin(&self, id: i64) -> Result<bool, String> {
        self.db
            .clipboard_toggle_pin(id)
            .map_err(|e| e.to_string())
    }

    pub fn delete(&self, id: i64) -> Result<(), String> {
        if let Some(removed_path) = self.db.clipboard_delete(id).map_err(|e| e.to_string())? {
            let _ = fs::remove_file(removed_path);
        }
        Ok(())
    }

    pub fn clear(&self, keep_pinned: bool) -> Result<usize, String> {
        let removed_paths = self
            .db
            .clipboard_clear(keep_pinned)
            .map_err(|e| e.to_string())?;
        let count = removed_paths.len();
        for p in removed_paths {
            let _ = fs::remove_file(p);
        }
        Ok(count)
    }
}

pub fn send_paste_shortcut() {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
            VK_CONTROL, VK_V,
        };
        let make_key = |vk: VIRTUAL_KEY, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    ..Default::default()
                },
            },
        };
        let inputs = [
            make_key(VK_CONTROL, false),
            make_key(VK_V, false),
            make_key(VK_V, true),
            make_key(VK_CONTROL, true),
        ];
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

fn current_clipboard_seq() -> u32 {
    #[cfg(windows)]
    {
        use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
        unsafe { GetClipboardSequenceNumber() }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

fn capture_current_clipboard(db: &Database, images_dir: &Path) -> bool {
    let Ok(mut cb) = arboard::Clipboard::new() else {
        return false;
    };

    // 1. Prefer text when present
    if let Ok(text) = cb.get_text() {
        let trimmed = text.trim();
        if !trimmed.is_empty() && text.len() <= 256 * 1024 {
            let kind = classify_text(trimmed);
            let preview = build_preview(&text);
            let hash = sha256_hex(format!("text:{}", text).as_bytes());
            let char_count = text.chars().count() as i32;
            return db
                .clipboard_upsert(kind, &text, &preview, &hash, 0, 0, char_count)
                .is_ok();
        }
    }

    // 2. Otherwise check image clipboard
    if let Ok(img) = cb.get_image() {
        if img.width > 0 && img.height > 0 && img.width <= 8000 && img.height <= 8000 {
            let hash = sha256_hex(&img.bytes);
            let filename = format!("{}.png", &hash[..16]);
            let file_path = images_dir.join(filename);
            if !file_path.is_file() {
                if let Ok(png_bytes) = encode_rgba_png(&img.bytes, img.width as u32, img.height as u32)
                {
                    let _ = fs::create_dir_all(images_dir);
                    if fs::write(&file_path, png_bytes).is_err() {
                        return false;
                    }
                } else {
                    return false;
                }
            }
            let path_str = file_path.to_string_lossy().to_string();
            let preview = format!("图片 {}×{}", img.width, img.height);
            return db
                .clipboard_upsert(
                    "image",
                    &path_str,
                    &preview,
                    &format!("img:{}", hash),
                    img.width as i32,
                    img.height as i32,
                    0,
                )
                .is_ok();
        }
    }

    false
}

pub fn classify_text(trimmed: &str) -> &'static str {
    if is_color_value(trimmed) {
        return "color";
    }
    if !trimmed.contains('\n')
        && !trimmed.contains(' ')
        && (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
    {
        return "url";
    }
    if looks_like_code(trimmed) {
        return "code";
    }
    "text"
}

fn is_color_value(s: &str) -> bool {
    if let Some(hex) = s.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    let lower = s.to_lowercase();
    (lower.starts_with("rgb(") || lower.starts_with("rgba(") || lower.starts_with("hsl("))
        && lower.ends_with(')')
        && s.len() <= 48
}

fn looks_like_code(s: &str) -> bool {
    let markers = [
        "fn ",
        "pub fn ",
        "function ",
        "const ",
        "let ",
        "import ",
        "export ",
        "class ",
        "def ",
        "SELECT ",
        "CREATE TABLE",
        "=>",
        "#!/",
        "```",
        "</",
    ];
    if markers.iter().any(|m| s.contains(m)) {
        return true;
    }
    let lines: Vec<&str> = s.lines().collect();
    if lines.len() >= 3 {
        let brace_or_semi = lines
            .iter()
            .filter(|l| {
                let t = l.trim();
                t.ends_with(';') || t.ends_with('{') || t == "}" || t.starts_with("    ")
            })
            .count();
        if brace_or_semi >= 2 {
            return true;
        }
    }
    false
}

fn build_preview(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(180)
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn encode_rgba_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

fn decode_png_rgba(png_bytes: &[u8]) -> Result<(Vec<u8>, usize, usize), String> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| "invalid png buffer size".to_string())?;
    let mut buf = vec![0; buf_size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let bytes = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for chunk in bytes.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        _ => return Err("unsupported png color type".to_string()),
    };
    Ok((rgba, info.width as usize, info.height as usize))
}

fn load_image_data_url(path: &str) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > 16 * 1024 * 1024 {
        return None;
    }
    Some(format!("data:image/png;base64,{}", BASE64.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_clipboard_text_types() {
        assert_eq!(classify_text("https://github.com/gongteng0215/LiteLauncher"), "url");
        assert_eq!(classify_text("#9333ea"), "color");
        assert_eq!(classify_text("rgb(147, 51, 234)"), "color");
        assert_eq!(classify_text("pub fn main() {\n  println!(\"hi\");\n}"), "code");
        assert_eq!(classify_text("Hello world, this is a plain sentence."), "text");
    }
}
