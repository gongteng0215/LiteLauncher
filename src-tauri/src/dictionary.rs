//! Offline English-Chinese Dictionary engine (ECDICT + FTS5) with lemmatization,
//! US/UK real human pronunciation cache, and one-click 770K full pack downloader.

use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Mutex,
    },
    time::Duration,
};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

pub const FULL_PACK_URL: &str =
    "https://github.com/gongteng0215/LiteLauncher/releases/download/v1.1.27/ecdict-fts.db";
pub const FULL_PACK_FILENAME: &str = "ecdict-fts.db";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryEntry {
    pub word: String,
    pub phonetic: String,
    pub definition: String,
    pub translation: String,
    pub pos: String,
    pub collins: i64,
    pub oxford: i64,
    pub tag: String,
    pub exchange: String,
    /// When the user searched an inflected form (e.g. "studied"), records the original token.
    pub lemma_from: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryLookupResult {
    pub query: String,
    /// "en" | "zh"
    pub mode: String,
    pub entry: Option<DictionaryEntry>,
    pub candidates: Vec<DictionaryEntry>,
    pub pack_type: String,
    pub word_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryStatus {
    /// "full" | "core" | "missing"
    pub pack_type: String,
    pub word_count: usize,
    pub has_fts: bool,
    pub db_path: String,
    pub downloading: bool,
    pub download_progress: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictBookmarkRecord {
    pub word: String,
    pub phonetic: String,
    pub translation: String,
    pub note: String,
    pub favorite: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryDownloadProgress {
    pub phase: String,
    pub percent: u8,
    pub downloaded_mb: f64,
    pub total_mb: f64,
    pub message: String,
}

struct OpenedDict {
    conn: Connection,
    pack_type: String,
    word_count: usize,
    has_fts: bool,
    db_path: PathBuf,
}

pub struct DictionaryEngine {
    app_data_dir: PathBuf,
    resource_dir: Option<PathBuf>,
    opened: Mutex<Option<OpenedDict>>,
    downloading: AtomicBool,
    download_progress: AtomicU8,
}

impl DictionaryEngine {
    pub fn open(app_data_dir: &Path, resource_dir: Option<PathBuf>) -> Self {
        let engine = Self {
            app_data_dir: app_data_dir.to_path_buf(),
            resource_dir,
            opened: Mutex::new(None),
            downloading: AtomicBool::new(false),
            download_progress: AtomicU8::new(0),
        };
        engine.reload();
        engine
    }

    fn candidate_db_paths(&self) -> Vec<(PathBuf, &'static str)> {
        let mut out = Vec::new();
        // 1. Downloaded 770K full pack in %APPDATA%\com.litelauncher.air\
        out.push((self.app_data_dir.join(FULL_PACK_FILENAME), "full"));
        // 2. Bundled Tauri resource in release install dir
        if let Some(ref res) = self.resource_dir {
            out.push((res.join("resources").join("ecdict.db"), "core"));
            out.push((res.join("ecdict.db"), "core"));
        }
        // 3. Dev-mode fallback next to Cargo.toml
        let dev_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("ecdict.db");
        out.push((dev_path, "core"));
        out
    }

    pub fn reload(&self) {
        for (path, kind) in self.candidate_db_paths() {
            if !path.is_file() {
                continue;
            }
            if let Ok(conn) = Connection::open_with_flags(
                &path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            ) {
                let count: usize = conn
                    .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get::<_, i64>(0))
                    .map(|v| v.max(0) as usize)
                    .unwrap_or(0);
                if count == 0 {
                    continue;
                }
                let has_fts: bool = conn
                    .query_row(
                        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='entries_translation_fts'",
                        [],
                        |_| Ok(true),
                    )
                    .optional()
                    .ok()
                    .flatten()
                    .unwrap_or(false);
                let pack_type = if count >= 100_000 {
                    "full".to_string()
                } else {
                    kind.to_string()
                };
                if let Ok(mut guard) = self.opened.lock() {
                    *guard = Some(OpenedDict {
                        conn,
                        pack_type,
                        word_count: count,
                        has_fts,
                        db_path: path,
                    });
                }
                return;
            }
        }
    }

    pub fn status(&self) -> DictionaryStatus {
        let downloading = self.downloading.load(Ordering::SeqCst);
        let download_progress = self.download_progress.load(Ordering::SeqCst);
        if let Ok(guard) = self.opened.lock() {
            if let Some(ref d) = *guard {
                return DictionaryStatus {
                    pack_type: d.pack_type.clone(),
                    word_count: d.word_count,
                    has_fts: d.has_fts,
                    db_path: d.db_path.to_string_lossy().to_string(),
                    downloading,
                    download_progress,
                };
            }
        }
        DictionaryStatus {
            pack_type: "missing".to_string(),
            word_count: 0,
            has_fts: false,
            db_path: String::new(),
            downloading,
            download_progress,
        }
    }

    pub fn lookup(&self, raw_query: &str) -> DictionaryLookupResult {
        let query = normalize_query(raw_query);
        let Ok(guard) = self.opened.lock() else {
            return empty_lookup(&query, "missing", 0);
        };
        let Some(ref dict) = *guard else {
            return empty_lookup(&query, "missing", 0);
        };

        if query.is_empty() {
            return empty_lookup(&query, &dict.pack_type, dict.word_count);
        }

        if is_chinese_lookup(&query) {
            let candidates = lookup_chinese(&dict.conn, dict.has_fts, &query, 14);
            let entry = candidates.first().cloned();
            return DictionaryLookupResult {
                query,
                mode: "zh".to_string(),
                entry,
                candidates,
                pack_type: dict.pack_type.clone(),
                word_count: dict.word_count,
            };
        }

        // English lookup: exact -> lemma/inflection -> prefix candidates
        let mut entry = query_exact_en(&dict.conn, &query);
        if entry.is_none() {
            entry = query_lemmatized_en(&dict.conn, &query);
        }
        let mut candidates = query_prefix_en(&dict.conn, &query, 12);
        if let Some(ref hit) = entry {
            candidates.retain(|c| !c.word.eq_ignore_ascii_case(&hit.word));
        } else if let Some(first) = candidates.first().cloned() {
            // If user typed a slightly different capitalization/space variant, keep candidates visible.
            if first.word.eq_ignore_ascii_case(&query) {
                entry = Some(first);
                candidates.remove(0);
            }
        }

        DictionaryLookupResult {
            query,
            mode: "en".to_string(),
            entry,
            candidates,
            pack_type: dict.pack_type.clone(),
            word_count: dict.word_count,
        }
    }

    pub fn suggest(&self, raw_prefix: &str, limit: usize) -> Vec<DictionaryEntry> {
        let q = normalize_query(raw_prefix);
        if q.is_empty() {
            return Vec::new();
        }
        let Ok(guard) = self.opened.lock() else {
            return Vec::new();
        };
        let Some(ref dict) = *guard else {
            return Vec::new();
        };
        let lim = limit.clamp(1, 20);
        if is_chinese_lookup(&q) {
            lookup_chinese(&dict.conn, dict.has_fts, &q, lim)
        } else {
            query_prefix_en(&dict.conn, &q, lim)
        }
    }

    /// Fast single-entry lookup used by smart routing (Launcher search, Screenshot Translate, F4 Selection).
    pub fn quick_lookup(&self, raw_text: &str) -> Option<DictionaryEntry> {
        let trimmed = raw_text.trim();
        if !is_dictionary_lookup_text(trimmed) {
            return None;
        }
        self.lookup(trimmed).entry
    }

    /// Fetches real human US/UK pronunciation MP3 with local disk caching under
    /// `%APPDATA%\com.litelauncher.air\dict-audio\{accent}\{word}.mp3`.
    pub fn get_audio_data_url(&self, word: &str, accent: &str) -> Result<String, String> {
        let clean = word.trim();
        if clean.is_empty() || clean.len() > 80 {
            return Err("invalid word for audio".to_string());
        }
        let acc = if accent.eq_ignore_ascii_case("uk") {
            "uk"
        } else {
            "us"
        };
        let safe_name: String = clean
            .to_lowercase()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let cache_dir = self.app_data_dir.join("dict-audio").join(acc);
        let cache_file = cache_dir.join(format!("{}.mp3", safe_name));

        if let Ok(bytes) = fs::read(&cache_file) {
            if bytes.len() > 500 {
                return Ok(format!("data:audio/mpeg;base64,{}", BASE64.encode(bytes)));
            }
        }

        let voice_type = if acc == "uk" { "1" } else { "2" };
        let encoded = urlencoding::encode(clean);
        let url = format!(
            "https://dict.youdao.com/dictvoice?audio={}&type={}",
            encoded, voice_type
        );
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(4))
            .timeout(Duration::from_secs(8))
            .build();
        let resp = agent
            .get(&url)
            .set(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) LiteLauncherAir/2.0",
            )
            .call()
            .map_err(|e| format!("Audio fetch failed: {}", e))?;

        let reader = resp.into_reader();
        let mut bytes = Vec::with_capacity(16 * 1024);
        reader
            .take(512 * 1024)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() < 500 {
            return Err("Audio response too small".to_string());
        }
        // Cache to local disk so repeated lookups work 100% offline.
        if fs::create_dir_all(&cache_dir).is_ok() {
            let _ = fs::write(&cache_file, &bytes);
        }
        Ok(format!("data:audio/mpeg;base64,{}", BASE64.encode(bytes)))
    }

    /// Streams the 770K pre-indexed `ecdict-fts.db` from GitHub Release with live progress events.
    pub fn start_download_full_pack(&self, app: &AppHandle) -> Result<(), String> {
        if self.downloading.swap(true, Ordering::SeqCst) {
            return Err("完整词库已在下载中".to_string());
        }
        self.download_progress.store(0, Ordering::SeqCst);

        let target_path = self.app_data_dir.join(FULL_PACK_FILENAME);
        let temp_path = self.app_data_dir.join(format!("{}.downloading", FULL_PACK_FILENAME));
        let _ = fs::create_dir_all(&self.app_data_dir);

        let res = (|| -> Result<(), String> {
            let _ = app.emit(
                "dictionary:download-progress",
                DictionaryDownloadProgress {
                    phase: "connecting".to_string(),
                    percent: 0,
                    downloaded_mb: 0.0,
                    total_mb: 159.1,
                    message: "正在连接 GitHub Release 下载完整词库...".to_string(),
                },
            );

            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(12))
                .timeout_read(Duration::from_secs(45))
                .build();
            let resp = agent
                .get(FULL_PACK_URL)
                .set("User-Agent", "LiteLauncher-Air/2.0")
                .call()
                .map_err(|e| format!("下载失败（请检查网络/代理）：{}", e))?;

            let total_bytes: u64 = resp
                .header("Content-Length")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(166_842_368);

            let mut reader = resp.into_reader();
            let mut file = fs::File::create(&temp_path).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut downloaded: u64 = 0;
            let mut last_pct: u8 = 255;

            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                downloaded += n as u64;
                let pct = ((downloaded as f64 / total_bytes.max(1) as f64) * 98.0)
                    .round()
                    .clamp(0.0, 98.0) as u8;
                if pct != last_pct {
                    last_pct = pct;
                    self.download_progress.store(pct, Ordering::SeqCst);
                    let _ = app.emit(
                        "dictionary:download-progress",
                        DictionaryDownloadProgress {
                            phase: "downloading".to_string(),
                            percent: pct,
                            downloaded_mb: (downloaded as f64) / (1024.0 * 1024.0),
                            total_mb: (total_bytes as f64) / (1024.0 * 1024.0),
                            message: format!(
                                "正在下载 77 万完整词库 ({:.1} / {:.1} MB)...",
                                downloaded as f64 / (1024.0 * 1024.0),
                                total_bytes as f64 / (1024.0 * 1024.0)
                            ),
                        },
                    );
                }
            }
            file.flush().map_err(|e| e.to_string())?;
            drop(file);

            let _ = app.emit(
                "dictionary:download-progress",
                DictionaryDownloadProgress {
                    phase: "verifying".to_string(),
                    percent: 99,
                    downloaded_mb: downloaded as f64 / (1024.0 * 1024.0),
                    total_mb: total_bytes as f64 / (1024.0 * 1024.0),
                    message: "正在校验 SQLite 词库完整性...".to_string(),
                },
            );

            // Verify SQLite integrity before swapping in.
            {
                let test_conn = Connection::open_with_flags(&temp_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(|e| format!("词库文件校验失败：{}", e))?;
                let count: i64 = test_conn
                    .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))
                    .map_err(|e| format!("词库表结构校验失败：{}", e))?;
                if count < 100_000 {
                    return Err(format!("词库条目数异常 ({})", count));
                }
            }

            // Close existing handle before replacing target file on Windows.
            if let Ok(mut guard) = self.opened.lock() {
                *guard = None;
            }
            if target_path.exists() {
                let _ = fs::remove_file(&target_path);
            }
            fs::rename(&temp_path, &target_path).map_err(|e| e.to_string())?;
            self.reload();

            self.download_progress.store(100, Ordering::SeqCst);
            let _ = app.emit(
                "dictionary:download-progress",
                DictionaryDownloadProgress {
                    phase: "done".to_string(),
                    percent: 100,
                    downloaded_mb: downloaded as f64 / (1024.0 * 1024.0),
                    total_mb: total_bytes as f64 / (1024.0 * 1024.0),
                    message: "77 万完整离线词库已启用！".to_string(),
                },
            );
            Ok(())
        })();

        if res.is_err() {
            let _ = fs::remove_file(&temp_path);
            self.reload();
        }
        self.downloading.store(false, Ordering::SeqCst);
        res
    }
}

fn empty_lookup(query: &str, pack_type: &str, word_count: usize) -> DictionaryLookupResult {
    DictionaryLookupResult {
        query: query.to_string(),
        mode: if is_chinese_lookup(query) {
            "zh".to_string()
        } else {
            "en".to_string()
        },
        entry: None,
        candidates: Vec::new(),
        pack_type: pack_type.to_string(),
        word_count,
    }
}

fn normalize_query(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '“' | '”' | '‘' | '’' | '(' | ')' | '[' | ']' | ',' | '.' | ';' | ':' | '!' | '?'
            )
        })
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn is_english_word_or_phrase(text: &str) -> bool {
    let t = normalize_query(text);
    if t.is_empty() || t.len() > 48 {
        return false;
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    if words.is_empty() || words.len() > 3 {
        return false;
    }
    t.chars()
        .all(|c| c.is_ascii_alphabetic() || matches!(c, ' ' | '-' | '\''))
        && t.chars().any(|c| c.is_ascii_alphabetic())
}

pub fn is_chinese_lookup(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > 12 {
        return false;
    }
    let has_cjk = t.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c));
    if !has_cjk {
        return false;
    }
    // Reject full Chinese sentences with punctuation.
    !t.chars()
        .any(|c| matches!(c, '。' | '，' | '！' | '？' | '；' | '\n' | '\r'))
}

pub fn is_dictionary_lookup_text(text: &str) -> bool {
    is_english_word_or_phrase(text) || is_chinese_lookup(text)
}

fn row_to_entry(row: &rusqlite::Row<'_>, lemma_from: Option<String>) -> rusqlite::Result<DictionaryEntry> {
    Ok(DictionaryEntry {
        word: row.get::<_, String>(0).unwrap_or_default(),
        phonetic: row.get::<_, String>(1).unwrap_or_default(),
        definition: row.get::<_, String>(2).unwrap_or_default(),
        translation: row.get::<_, String>(3).unwrap_or_default(),
        pos: row.get::<_, String>(4).unwrap_or_default(),
        collins: row.get::<_, i64>(5).unwrap_or(0),
        oxford: row.get::<_, i64>(6).unwrap_or(0),
        tag: row.get::<_, String>(7).unwrap_or_default(),
        exchange: row.get::<_, String>(8).unwrap_or_default(),
        lemma_from,
    })
}

fn query_exact_en(conn: &Connection, word: &str) -> Option<DictionaryEntry> {
    let lower = word.to_lowercase();
    conn.query_row(
        "SELECT word, COALESCE(phonetic,''), COALESCE(definition,''), COALESCE(translation,''),
                COALESCE(pos,''), COALESCE(collins,0), COALESCE(oxford,0), COALESCE(tag,''), COALESCE(exchange,'')
         FROM entries WHERE word = ?1 COLLATE NOCASE
         ORDER BY CASE WHEN word = ?2 THEN 0 ELSE 1 END, oxford DESC, collins DESC
         LIMIT 1",
        params![lower, word],
        |r| row_to_entry(r, None),
    )
    .optional()
    .ok()
    .flatten()
}

fn candidate_lemmas(word_lower: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_unique = |s: String| {
        if s.len() >= 2 && s != word_lower && !out.contains(&s) {
            out.push(s);
        }
    };
    if let Some(stem) = word_lower.strip_suffix("'s") {
        push_unique(stem.to_string());
    }
    if let Some(stem) = word_lower.strip_suffix("ies") {
        push_unique(format!("{}y", stem));
    }
    if let Some(stem) = word_lower.strip_suffix("ied") {
        push_unique(format!("{}y", stem));
    }
    if let Some(stem) = word_lower.strip_suffix("ier") {
        push_unique(format!("{}y", stem));
    }
    if let Some(stem) = word_lower.strip_suffix("iest") {
        push_unique(format!("{}y", stem));
    }
    if let Some(stem) = word_lower.strip_suffix("ves") {
        push_unique(format!("{}f", stem));
        push_unique(format!("{}fe", stem));
    }
    if let Some(stem) = word_lower.strip_suffix("es") {
        push_unique(stem.to_string());
        push_unique(format!("{}e", stem));
    }
    if let Some(stem) = word_lower.strip_suffix('s') {
        push_unique(stem.to_string());
    }
    if let Some(stem) = word_lower.strip_suffix("ing") {
        push_unique(stem.to_string());
        push_unique(format!("{}e", stem));
        // doubled consonant: running -> run
        let b = stem.as_bytes();
        if b.len() >= 2 && b[b.len() - 1] == b[b.len() - 2] {
            push_unique(stem[..stem.len() - 1].to_string());
        }
    }
    if let Some(stem) = word_lower.strip_suffix("ed") {
        push_unique(stem.to_string());
        push_unique(format!("{}e", stem));
        let b = stem.as_bytes();
        if b.len() >= 2 && b[b.len() - 1] == b[b.len() - 2] {
            push_unique(stem[..stem.len() - 1].to_string());
        }
    }
    if let Some(stem) = word_lower.strip_suffix("er") {
        push_unique(stem.to_string());
        push_unique(format!("{}e", stem));
    }
    if let Some(stem) = word_lower.strip_suffix("est") {
        push_unique(stem.to_string());
        push_unique(format!("{}e", stem));
    }
    if let Some(stem) = word_lower.strip_suffix("ly") {
        push_unique(stem.to_string());
    }
    out
}

fn query_lemmatized_en(conn: &Connection, word: &str) -> Option<DictionaryEntry> {
    let lower = word.to_lowercase();
    if lower.contains(' ') {
        return None;
    }
    for cand in candidate_lemmas(&lower) {
        if let Some(mut entry) = query_exact_en(conn, &cand) {
            entry.lemma_from = Some(word.to_string());
            return Some(entry);
        }
    }
    // Also check ECDICT `exchange` column for irregular forms (e.g. "mice" -> "0:mouse" or "s:mice").
    let pattern = format!("%:{}%", lower);
    if let Ok(mut stmt) = conn.prepare(
        "SELECT word, COALESCE(phonetic,''), COALESCE(definition,''), COALESCE(translation,''),
                COALESCE(pos,''), COALESCE(collins,0), COALESCE(oxford,0), COALESCE(tag,''), COALESCE(exchange,'')
         FROM entries WHERE exchange LIKE ?1
         ORDER BY oxford DESC, collins DESC, length(word) ASC
         LIMIT 8",
    ) {
        if let Ok(rows) = stmt.query_map(params![pattern], |r| row_to_entry(r, Some(word.to_string()))) {
            for entry in rows.flatten() {
                let exact_token = entry.exchange.split('/').any(|part| {
                    part.split_once(':')
                        .map(|(_, val)| val.eq_ignore_ascii_case(&lower))
                        .unwrap_or(false)
                });
                if exact_token {
                    return Some(entry);
                }
            }
        }
    }
    None
}

fn query_prefix_en(conn: &Connection, prefix: &str, limit: usize) -> Vec<DictionaryEntry> {
    let lower = prefix.to_lowercase();
    // Range query uses the B-tree index `idx_entries_word` cleanly (microseconds even on 770K rows!).
    let upper = next_prefix_bound(&lower);
    let sql = if upper.is_some() {
        "SELECT word, COALESCE(phonetic,''), COALESCE(definition,''), COALESCE(translation,''),
                COALESCE(pos,''), COALESCE(collins,0), COALESCE(oxford,0), COALESCE(tag,''), COALESCE(exchange,'')
         FROM entries
         WHERE word >= ?1 AND word < ?2
         ORDER BY oxford DESC, collins DESC, length(word) ASC, word ASC
         LIMIT ?3"
    } else {
        "SELECT word, COALESCE(phonetic,''), COALESCE(definition,''), COALESCE(translation,''),
                COALESCE(pos,''), COALESCE(collins,0), COALESCE(oxford,0), COALESCE(tag,''), COALESCE(exchange,'')
         FROM entries
         WHERE word LIKE ?1
         ORDER BY oxford DESC, collins DESC, length(word) ASC, word ASC
         LIMIT ?2"
    };

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(hi) = upper {
        if let Ok(mut stmt) = conn.prepare(sql) {
            if let Ok(rows) = stmt.query_map(params![lower, hi, limit as i64], |r| row_to_entry(r, None)) {
                for item in rows.flatten() {
                    if seen.insert(item.word.to_lowercase()) {
                        out.push(item);
                    }
                }
            }
        }
    } else if let Ok(mut stmt) = conn.prepare(sql) {
        let pat = format!("{}%", lower);
        if let Ok(rows) = stmt.query_map(params![pat, limit as i64], |r| row_to_entry(r, None)) {
            for item in rows.flatten() {
                if seen.insert(item.word.to_lowercase()) {
                    out.push(item);
                }
            }
        }
    }
    out
}

fn next_prefix_bound(s: &str) -> Option<String> {
    let mut chars: Vec<char> = s.chars().collect();
    while let Some(last) = chars.pop() {
        if let Some(next_ch) = char::from_u32(last as u32 + 1) {
            chars.push(next_ch);
            return Some(chars.into_iter().collect());
        }
    }
    None
}

fn score_chinese_entry(query: &str, entry: &DictionaryEntry) -> i64 {
    let norm = query.trim();
    let tr = entry.translation.replace("\\n", "\n");
    if !tr.contains(norm) {
        return 0;
    }
    let mut score = 100i64;
    // Strong boost if query is an exact standalone meaning token (delimited by punctuation / line break).
    let exact_meaning = tr
        .split(|c: char| matches!(c, '\n' | ';' | '；' | ',' | '，' | ' ' | '、'))
        .any(|seg| {
            let cleaned = seg
                .trim()
                .trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '.' || c == ' ');
            cleaned == norm
        });
    if exact_meaning {
        score += 180;
    } else if norm.chars().count() == 1 {
        // Single Chinese character must match a standalone gloss to avoid noise.
        return 0;
    }
    score += entry.oxford * 90 + entry.collins * 28;
    if !entry.word.contains(' ') {
        score += 35;
    }
    score -= (entry.word.len() as i64).min(24);
    score
}

fn lookup_chinese(conn: &Connection, has_fts: bool, query: &str, limit: usize) -> Vec<DictionaryEntry> {
    let clean = query.trim();
    if clean.is_empty() {
        return Vec::new();
    }
    let mut raw_hits: Vec<DictionaryEntry> = Vec::new();

    if has_fts {
        let fts_q = format!("\"{}\"", clean.replace('"', "\"\""));
        if let Ok(mut stmt) = conn.prepare(
            "SELECT e.word, COALESCE(e.phonetic,''), COALESCE(e.definition,''), COALESCE(e.translation,''),
                    COALESCE(e.pos,''), COALESCE(e.collins,0), COALESCE(e.oxford,0), COALESCE(e.tag,''), COALESCE(e.exchange,'')
             FROM entries_translation_fts f
             JOIN entries e ON e.rowid = f.rowid
             WHERE entries_translation_fts MATCH ?1
             LIMIT 120",
        ) {
            if let Ok(rows) = stmt.query_map(params![fts_q], |r| row_to_entry(r, None)) {
                for item in rows.flatten() {
                    raw_hits.push(item);
                }
            }
        }
    }

    if raw_hits.is_empty() {
        let pat = format!("%{}%", clean);
        if let Ok(mut stmt) = conn.prepare(
            "SELECT word, COALESCE(phonetic,''), COALESCE(definition,''), COALESCE(translation,''),
                    COALESCE(pos,''), COALESCE(collins,0), COALESCE(oxford,0), COALESCE(tag,''), COALESCE(exchange,'')
             FROM entries
             WHERE translation LIKE ?1
             ORDER BY oxford DESC, collins DESC, length(word) ASC
             LIMIT 120",
        ) {
            if let Ok(rows) = stmt.query_map(params![pat], |r| row_to_entry(r, None)) {
                for item in rows.flatten() {
                    raw_hits.push(item);
                }
            }
        }
    }

    let mut scored: Vec<(i64, DictionaryEntry)> = raw_hits
        .into_iter()
        .filter_map(|e| {
            let s = score_chinese_entry(clean, &e);
            if s > 0 {
                Some((s, e))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.word.cmp(&b.1.word)));

    let mut seen = HashSet::new();
    scored
        .into_iter()
        .filter(|(_, e)| seen.insert(e.word.to_lowercase()))
        .take(limit)
        .map(|(_, e)| e)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_ecdict_lookup_lemma_and_chinese_work() {
        let dev_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let engine = DictionaryEngine::open(&dev_dir.join("target"), Some(dev_dir.clone()));
        let st = engine.status();
        println!("DICT STATUS: {:?}", st);
        assert!(st.word_count >= 7000, "core ecdict should load >=7000 words");

        let exact = engine.lookup("abandon");
        assert_eq!(exact.entry.as_ref().map(|e| e.word.as_str()), Some("abandon"));

        let lemma = engine.lookup("abandoned");
        println!("LEMMA 'abandoned' => {:?}", lemma.entry.as_ref().map(|e| (&e.word, &e.lemma_from)));
        assert!(lemma.entry.is_some());

        let zh = engine.lookup("苹果");
        println!("ZH '苹果' => {:?}", zh.candidates.iter().take(3).map(|e| &e.word).collect::<Vec<_>>());
        assert!(zh.candidates.iter().any(|e| e.word.eq_ignore_ascii_case("apple")));
    }
}
