use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::db::Database;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateConfig {
    /// "baidu" | "llm"
    pub provider: String,
    pub baidu_app_id: String,
    pub baidu_secret: String,
    pub llm_api_url: String,
    pub llm_api_key: String,
    pub llm_model: String,
    /// "zh" | "en" | "auto"
    pub target_lang: String,
}

impl Default for TranslateConfig {
    fn default() -> Self {
        Self {
            provider: "baidu".to_string(),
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

    if config.provider == "llm" {
        translate_llm(trimmed, config, &target)
    } else {
        translate_baidu(trimmed, config, &target)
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
            "未配置百度翻译凭证（请在设置 → 截图/翻译中填写 AppID 和 Secret，或切换大模型翻译）"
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
            ("to", target_lang),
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

fn translate_llm(
    text: &str,
    config: &TranslateConfig,
    target_lang: &str,
) -> Result<TranslateResult, String> {
    let url = config.llm_api_url.trim();
    let key = config.llm_api_key.trim();
    let model = config.llm_model.trim();
    if url.is_empty() || key.is_empty() || model.is_empty() {
        return Err(
            "未配置大模型翻译参数（请在设置中填写 API URL、API Key 与 Model）".to_string(),
        );
    }

    let target_name = if target_lang == "zh" {
        "Simplified Chinese"
    } else {
        "English"
    };
    let payload = serde_json::json!({
        "model": model,
        "temperature": 0.2,
        "messages": [
            {
                "role": "system",
                "content": format!("You are a concise translator. Translate the user text into {}. Output only the translation with original line breaks preserved.", target_name)
            },
            { "role": "user", "content": text }
        ]
    });

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build();
    let resp = agent
        .post(url)
        .set("Authorization", &format!("Bearer {}", key))
        .set("Content-Type", "application/json")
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
