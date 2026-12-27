use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::db::Database;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TranslateConfig {
    /// "bing" | "google" | "deepl" | "llm" | "baidu"
    pub provider: String,
    pub deepl_api_key: String,
    pub baidu_app_id: String,
    pub baidu_secret: String,
    pub llm_api_url: String,
    pub llm_api_key: String,
    pub llm_model: String,
    /// "auto" | "zh" | "en" | "ja" | "ko" | "fr" | "de"
    pub target_lang: String,
}

impl Default for TranslateConfig {
    fn default() -> Self {
        Self {
            provider: "bing".to_string(),
            deepl_api_key: String::new(),
            baidu_app_id: String::new(),
            baidu_secret: String::new(),
            llm_api_url: "https://api.openai.com/v1/chat/completions".to_string(),
            llm_api_key: String::new(),
            llm_model: "gpt-4o-mini".to_string(),
            target_lang: "auto".to_string(),
        }
    }
}

impl TranslateConfig {
    pub fn load(db: &Database) -> Self {
        db.get_setting("translate_config")
            .and_then(|raw| serde_json::from_str::<TranslateConfig>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, db: &Database) -> Result<Self, String> {
        let json = serde_json::to_string(self).map_err(|e| e.to_string())?;
        db.set_setting("translate_config", &json)
            .map_err(|e| e.to_string())?;
        Ok(self.clone())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateResult {
    pub source_text: String,
    pub translated_text: String,
    pub provider: String,
    pub target_lang: String,
}

fn has_mostly_cjk(text: &str) -> bool {
    let mut cjk = 0usize;
    let mut latin = 0usize;
    for ch in text.chars() {
        if ('\u{4e00}'..='\u{9fff}').contains(&ch) {
            cjk += 1;
        } else if ch.is_ascii_alphabetic() {
            latin += 1;
        }
    }
    cjk > 0 && cjk * 3 >= latin
}

pub fn resolve_target_lang(text: &str, configured: &str, default_to_zh: bool) -> String {
    match configured {
        "zh" => "zh".to_string(),
        "en" => "en".to_string(),
        "ja" => "ja".to_string(),
        "ko" => "ko".to_string(),
        "fr" => "fr".to_string(),
        "de" => "de".to_string(),
        _ => {
            if has_mostly_cjk(text) {
                "en".to_string()
            } else if default_to_zh {
                "zh".to_string()
            } else {
                "en".to_string()
            }
        }
    }
}

pub fn translate_text(
    text: &str,
    config: &TranslateConfig,
    default_to_zh: bool,
) -> Result<TranslateResult, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("empty text".to_string());
    }
    let target = resolve_target_lang(trimmed, &config.target_lang, default_to_zh);

    match config.provider.trim().to_lowercase().as_str() {
        "google" => translate_google(trimmed, &target),
        "deepl" => translate_deepl(trimmed, config, &target),
        "llm" => translate_llm(trimmed, config, &target),
        "baidu" => translate_baidu(trimmed, config, &target),
        _ => translate_bing(trimmed, &target),
    }
}

// ==================== 1. Microsoft Bing Translate (Free, Zero-Config) ====================

#[derive(Clone)]
struct BingSession {
    origin: String,
    ig: String,
    iid: String,
    key: String,
    token: String,
    fetched_at: Instant,
}

static BING_SESSION_CACHE: OnceLock<Mutex<Option<BingSession>>> = OnceLock::new();

const DESKTOP_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn extract_between<'a>(haystack: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    let start = haystack.find(prefix)? + prefix.len();
    let rest = &haystack[start..];
    let end = rest.find(suffix)?;
    Some(&rest[..end])
}

fn extract_bing_abuse_params(html: &str) -> Option<(String, String)> {
    let marker = "params_AbusePreventionHelper";
    let pos = html.find(marker)?;
    let slice = &html[pos..];
    let lb = slice.find('[')?;
    let rb = slice[lb..].find(']')?;
    let inside = &slice[lb + 1..lb + rb];
    let mut parts = inside.splitn(3, ',');
    let key = parts.next()?.trim().trim_matches('"').to_string();
    let token = parts.next()?.trim().trim_matches('"').to_string();
    if key.is_empty() || token.is_empty() {
        return None;
    }
    Some((key, token))
}

fn extract_origin(url: &str) -> String {
    if let Some(scheme_end) = url.find("://") {
        let rest = &url[scheme_end + 3..];
        let host_end = rest.find('/').unwrap_or(rest.len());
        return format!("{}://{}", &url[..scheme_end], &rest[..host_end]);
    }
    "https://www.bing.com".to_string()
}

fn fetch_bing_session(force_refresh: bool) -> Result<BingSession, String> {
    let cache = BING_SESSION_CACHE.get_or_init(|| Mutex::new(None));
    if !force_refresh {
        if let Ok(guard) = cache.lock() {
            if let Some(ref sess) = *guard {
                if sess.fetched_at.elapsed() < Duration::from_secs(10 * 60) {
                    return Ok(sess.clone());
                }
            }
        }
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .build();
    let resp = agent
        .get("https://cn.bing.com/translator")
        .set("User-Agent", DESKTOP_UA)
        .call()
        .map_err(|e| format!("Bing Translate session fetch failed: {}", e))?;
    let origin = extract_origin(resp.get_url());
    let html = resp
        .into_string()
        .map_err(|e| format!("Bing Translate page read failed: {}", e))?;

    let ig = extract_between(&html, "IG:\"", "\"")
        .ok_or_else(|| "Bing Translate missing IG token".to_string())?
        .to_string();
    let iid = extract_between(&html, "data-iid=\"", "\"")
        .unwrap_or("translator.5023")
        .to_string();
    let (key, token) = extract_bing_abuse_params(&html)
        .ok_or_else(|| "Bing Translate missing auth params".to_string())?;

    let sess = BingSession {
        origin,
        ig,
        iid,
        key,
        token,
        fetched_at: Instant::now(),
    };
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(sess.clone());
    }
    Ok(sess)
}

fn map_bing_lang(target_lang: &str) -> &'static str {
    match target_lang {
        "zh" => "zh-Hans",
        "ja" => "ja",
        "ko" => "ko",
        "fr" => "fr",
        "de" => "de",
        _ => "en",
    }
}

fn translate_bing(text: &str, target_lang: &str) -> Result<TranslateResult, String> {
    let to = map_bing_lang(target_lang);

    for attempt in 0..2 {
        let sess = fetch_bing_session(attempt > 0)?;
        let url = format!(
            "{}/ttranslatev3?isVertical=1&IG={}&IID={}.1",
            sess.origin, sess.ig, sess.iid
        );
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(6))
            .timeout(Duration::from_secs(14))
            .build();
        let req = agent
            .post(&url)
            .set("User-Agent", DESKTOP_UA)
            .set("Origin", &sess.origin)
            .set("Referer", &format!("{}/translator", sess.origin))
            .send_form(&[
                ("fromLang", "auto-detect"),
                ("to", to),
                ("text", text),
                ("token", &sess.token),
                ("key", &sess.key),
                ("tryFetchingGenderDebiasedTranslations", "true"),
            ]);

        match req {
            Ok(resp) => {
                let body: Value = resp.into_json().map_err(|e| e.to_string())?;
                if let Some(translated) = body
                    .pointer("/0/translations/0/text")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                {
                    return Ok(TranslateResult {
                        source_text: text.to_string(),
                        translated_text: translated,
                        provider: "bing".to_string(),
                        target_lang: target_lang.to_string(),
                    });
                }
                if attempt == 0 {
                    continue;
                }
                return Err("Bing Translate returned empty result".to_string());
            }
            Err(_) if attempt == 0 => continue,
            Err(e) => {
                return Err(format!("Bing Translate request failed: {}", e));
            }
        }
    }
    Err("Bing Translate failed after session refresh".to_string())
}

// ==================== 2. Google Translate (Free, Zero-Config) ====================

fn map_google_lang(target_lang: &str) -> &'static str {
    match target_lang {
        "zh" => "zh-CN",
        "ja" => "ja",
        "ko" => "ko",
        "fr" => "fr",
        "de" => "de",
        _ => "en",
    }
}

fn translate_google(text: &str, target_lang: &str) -> Result<TranslateResult, String> {
    let tl = map_google_lang(target_lang);
    let encoded = urlencoding::encode(text);
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={}&dt=t&q={}",
        tl, encoded
    );

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .build();
    let resp = agent
        .get(&url)
        .set(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .call()
        .map_err(|e| format!("Google Translate request failed (检查网络或切换 Bing): {}", e))?;

    let body: Value = resp.into_json().map_err(|e| e.to_string())?;
    let mut out = String::new();
    if let Some(segments) = body.get(0).and_then(Value::as_array) {
        for seg in segments {
            if let Some(piece) = seg.get(0).and_then(Value::as_str) {
                out.push_str(piece);
            }
        }
    }
    let translated = out.trim().to_string();
    if translated.is_empty() {
        return Err("Google Translate returned empty result".to_string());
    }

    Ok(TranslateResult {
        source_text: text.to_string(),
        translated_text: translated,
        provider: "google".to_string(),
        target_lang: target_lang.to_string(),
    })
}

// ==================== 3. DeepL Official API (Free / Pro Auto-Detect) ====================

fn map_deepl_lang(target_lang: &str) -> &'static str {
    match target_lang {
        "zh" => "ZH-HANS",
        "ja" => "JA",
        "ko" => "KO",
        "fr" => "FR",
        "de" => "DE",
        _ => "EN",
    }
}

fn translate_deepl(
    text: &str,
    config: &TranslateConfig,
    target_lang: &str,
) -> Result<TranslateResult, String> {
    let key = config.deepl_api_key.trim();
    if key.is_empty() {
        return Err(
            "未配置 DeepL Auth Key（请在设置 → 截图/翻译中填写 DeepL Key，或使用免配置 Bing / Google 翻译）"
                .to_string(),
        );
    }

    let endpoint = if key.ends_with(":fx") {
        "https://api-free.deepl.com/v2/translate"
    } else {
        "https://api.deepl.com/v2/translate"
    };

    let payload = serde_json::json!({
        "text": [text],
        "target_lang": map_deepl_lang(target_lang),
    });

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(15))
        .build();
    let resp = agent
        .post(endpoint)
        .set("Authorization", &format!("DeepL-Auth-Key {}", key))
        .set("Content-Type", "application/json")
        .send_json(payload)
        .map_err(|e| format!("DeepL API request failed: {}", e))?;

    let body: Value = resp.into_json().map_err(|e| e.to_string())?;
    let translated = body
        .pointer("/translations/0/text")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "DeepL API returned empty result".to_string())?;

    Ok(TranslateResult {
        source_text: text.to_string(),
        translated_text: translated,
        provider: "deepl".to_string(),
        target_lang: target_lang.to_string(),
    })
}

// ==================== 4. Baidu Translate (Optional Legacy) ====================

fn map_baidu_lang(target_lang: &str) -> &'static str {
    match target_lang {
        "zh" => "zh",
        "ja" => "jp",
        "ko" => "kor",
        "fr" => "fra",
        "de" => "de",
        _ => "en",
    }
}

fn translate_baidu(
    text: &str,
    config: &TranslateConfig,
    target_lang: &str,
) -> Result<TranslateResult, String> {
    let app_id = config.baidu_app_id.trim();
    let secret = config.baidu_secret.trim();
    if app_id.is_empty() || secret.is_empty() {
        return Err(
            "未配置百度翻译凭证（请在设置 → 截图/翻译中填写 AppID 和 Secret，或切换免配置 Bing / Google 翻译）"
                .to_string(),
        );
    }

    let salt = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(123456)
        .to_string();
    let sign_input = format!("{}{}{}{}", app_id, text, salt, secret);
    let sign = format!("{:x}", md5::compute(sign_input.as_bytes()));

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(12))
        .build();
    let resp = agent
        .post("https://fanyi-api.baidu.com/api/trans/vip/translate")
        .send_form(&[
            ("q", text),
            ("from", "auto"),
            ("to", map_baidu_lang(target_lang)),
            ("appid", app_id),
            ("salt", &salt),
            ("sign", &sign),
        ])
        .map_err(|e| format!("Baidu Translate request failed: {}", e))?;

    let body: Value = resp.into_json().map_err(|e| e.to_string())?;
    if let Some(code) = body.get("error_code").and_then(Value::as_str) {
        let msg = body
            .get("error_msg")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        return Err(format!("Baidu Translate error {}: {}", code, msg));
    }

    let mut lines = Vec::new();
    if let Some(arr) = body.get("trans_result").and_then(Value::as_array) {
        for item in arr {
            if let Some(dst) = item.get("dst").and_then(Value::as_str) {
                lines.push(dst.to_string());
            }
        }
    }
    if lines.is_empty() {
        return Err("Baidu Translate returned empty result".to_string());
    }

    Ok(TranslateResult {
        source_text: text.to_string(),
        translated_text: lines.join("\n"),
        provider: "baidu".to_string(),
        target_lang: target_lang.to_string(),
    })
}

// ==================== 5. OpenAI-Compatible LLM Translate ====================

fn translate_llm(
    text: &str,
    config: &TranslateConfig,
    target_lang: &str,
) -> Result<TranslateResult, String> {
    let url = config.llm_api_url.trim();
    let key = config.llm_api_key.trim();
    let model = config.llm_model.trim();
    let is_local = url.contains("localhost") || url.contains("127.0.0.1");
    if url.is_empty() || model.is_empty() || (key.is_empty() && !is_local) {
        return Err(
            "未配置大模型翻译参数（请在设置中填写 API URL、API Key 与 Model）".to_string(),
        );
    }

    let target_name = match target_lang {
        "zh" => "Simplified Chinese",
        "ja" => "Japanese",
        "ko" => "Korean",
        "fr" => "French",
        "de" => "German",
        _ => "English",
    };
    let payload = serde_json::json!({
        "model": model,
        "temperature": 0.2,
        "messages": [
            {
                "role": "system",
                "content": format!("You are an accurate, fluent translator. Translate the user text into {}. Output only the translation with original line breaks preserved.", target_name)
            },
            { "role": "user", "content": text }
        ]
    });

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(25))
        .build();
    let mut req = agent.post(url).set("Content-Type", "application/json");
    if !key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {}", key));
    }
    let resp = req
        .send_json(payload)
        .map_err(|e| format!("LLM translate request failed: {}", e))?;

    let body: Value = resp.into_json().map_err(|e| e.to_string())?;
    let translated = body
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "LLM API returned empty translation".to_string())?;

    Ok(TranslateResult {
        source_text: text.to_string(),
        translated_text: translated,
        provider: format!("llm:{}", model),
        target_lang: target_lang.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_provider_is_bing_and_legacy_json_deserializes() {
        let def = TranslateConfig::default();
        assert_eq!(def.provider, "bing");

        let legacy = r#"{"provider":"baidu","baiduAppId":"123","baiduSecret":"456","targetLang":"auto"}"#;
        let parsed: TranslateConfig = serde_json::from_str(legacy).expect("legacy json");
        assert_eq!(parsed.provider, "baidu");
        assert_eq!(parsed.baidu_app_id, "123");
        assert_eq!(parsed.deepl_api_key, "");
        assert_eq!(resolve_target_lang("hello world", "auto", true), "zh");
        assert_eq!(resolve_target_lang("你好世界", "auto", true), "en");
    }
}
