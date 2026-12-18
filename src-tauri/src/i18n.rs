use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    ZhCn,
    EnUs,
}

impl Locale {
    pub fn code(self) -> &'static str {
        match self {
            Locale::ZhCn => "zh-CN",
            Locale::EnUs => "en-US",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        if raw.trim().to_ascii_lowercase().starts_with("en") {
            Locale::EnUs
        } else {
            Locale::ZhCn
        }
    }

    pub fn detect_system() -> Self {
        match sys_locale::get_locale() {
            Some(loc) => Self::from_str_lossy(&loc),
            None => Locale::ZhCn,
        }
    }
}

#[derive(Debug, Deserialize)]
struct LocaleFile {
    app: AppStrings,
    tray: TrayStrings,
}

#[derive(Debug, Deserialize)]
struct AppStrings {
    tooltip: String,
}

#[derive(Debug, Deserialize)]
struct TrayStrings {
    show: String,
    quit: String,
}

pub struct BackendStrings {
    pub tooltip: String,
    pub tray_show: String,
    pub tray_quit: String,
}

pub fn load_strings(locale: Locale) -> BackendStrings {
    let raw = match locale {
        Locale::ZhCn => include_str!("../../locales/zh-CN.json"),
        Locale::EnUs => include_str!("../../locales/en-US.json"),
    };
    let parsed: LocaleFile =
        serde_json::from_str(raw).expect("embedded locale JSON must be valid");
    BackendStrings {
        tooltip: parsed.app.tooltip,
        tray_show: parsed.tray.show,
        tray_quit: parsed.tray.quit,
    }
}
