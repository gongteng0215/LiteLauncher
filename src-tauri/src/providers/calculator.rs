use crate::i18n::Locale;
use crate::types::{ItemType, LaunchItem};

use super::CommandProvider;

pub struct CalculatorProvider;

impl CommandProvider for CalculatorProvider {
    fn id(&self) -> &'static str {
        "calculator"
    }

    fn query_items(&self, query: &str, locale: Locale) -> Vec<LaunchItem> {
        let trimmed = query.trim();
        let (explicit, expr_raw) = if let Some(rest) = trimmed
            .strip_prefix("calc ")
            .or_else(|| trimmed.strip_prefix("Calc "))
            .or_else(|| trimmed.strip_prefix("="))
        {
            (true, rest.trim())
        } else {
            (false, trimmed)
        };

        if expr_raw.is_empty() || !looks_like_math(expr_raw, explicit) {
            return Vec::new();
        }

        let normalized = expr_raw.replace('×', "*").replace('÷', "/").replace('，', "");
        let Ok(value) = meval::eval_str(&normalized) else {
            return Vec::new();
        };
        if !value.is_finite() {
            return Vec::new();
        }

        let formatted = format_number(value);
        // Avoid echoing a bare number like "123" back as "= 123".
        if !explicit && formatted == normalized {
            return Vec::new();
        }

        let subtitle = match locale {
            Locale::ZhCn => format!("{} = {}（回车复制结果）", expr_raw, formatted),
            Locale::EnUs => format!("{} = {} (Enter to copy)", expr_raw, formatted),
        };

        vec![LaunchItem {
            id: format!("plugin:calculator:{}", expr_raw),
            title: formatted.clone(),
            subtitle,
            target: format!("command:copy:{}", formatted),
            item_type: ItemType::Command,
            keywords: "calc calculator 计算器".to_string(),
            pinned: false,
            provider_id: self.id().to_string(),
            score: 1200,
            copy_value: Some(formatted),
            icon_path: None,
        }]
    }
}

fn looks_like_math(expr: &str, explicit: bool) -> bool {
    if expr.len() > 160 {
        return false;
    }
    let has_digit = expr.chars().any(|c| c.is_ascii_digit());
    if !has_digit {
        return false;
    }
    if explicit {
        return true;
    }
    let has_op = expr
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '^' | '%' | '×' | '÷'));
    if !has_op {
        return false;
    }
    // Reject paths or URLs like "2024/01/file" or "a-b-c" with too many letters.
    expr.chars().all(|c| {
        c.is_ascii_digit()
            || matches!(
                c,
                '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')' | '.' | ' ' | '×' | '÷'
            )
            || c.is_ascii_alphabetic()
    })
}

fn format_number(value: f64) -> String {
    if (value - value.round()).abs() < 1e-10 && value.abs() < 1e15 {
        format!("{}", value.round() as i64)
    } else {
        let s = format!("{:.10}", value);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}
