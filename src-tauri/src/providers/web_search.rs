use crate::i18n::Locale;
use crate::types::{ItemType, LaunchItem};

use super::CommandProvider;

struct Engine {
    prefix: &'static str,
    name_zh: &'static str,
    name_en: &'static str,
    url_template: &'static str,
}

const ENGINES: &[Engine] = &[
    Engine {
        prefix: "g",
        name_zh: "Google 搜索",
        name_en: "Search Google",
        url_template: "https://www.google.com/search?q={q}",
    },
    Engine {
        prefix: "bd",
        name_zh: "百度搜索",
        name_en: "Search Baidu",
        url_template: "https://www.baidu.com/s?wd={q}",
    },
    Engine {
        prefix: "bing",
        name_zh: "Bing 搜索",
        name_en: "Search Bing",
        url_template: "https://www.bing.com/search?q={q}",
    },
    Engine {
        prefix: "gh",
        name_zh: "GitHub 搜索",
        name_en: "Search GitHub",
        url_template: "https://github.com/search?q={q}",
    },
];

pub struct WebSearchProvider;

impl CommandProvider for WebSearchProvider {
    fn id(&self) -> &'static str {
        "web-search"
    }

    fn query_items(&self, query: &str, locale: Locale) -> Vec<LaunchItem> {
        let trimmed = query.trim();
        let Some((head, rest)) = trimmed.split_once(char::is_whitespace) else {
            return Vec::new();
        };
        let keyword = rest.trim();
        if keyword.is_empty() {
            return Vec::new();
        }
        let head_lower = head.to_ascii_lowercase();
        let Some(engine) = ENGINES.iter().find(|e| e.prefix == head_lower) else {
            return Vec::new();
        };

        let encoded = urlencoding::encode(keyword);
        let url = engine.url_template.replace("{q}", &encoded);
        let label = match locale {
            Locale::ZhCn => engine.name_zh,
            Locale::EnUs => engine.name_en,
        };

        vec![LaunchItem {
            id: format!("plugin:web:{}:{}", engine.prefix, keyword),
            title: format!("{}: {}", label, keyword),
            subtitle: url.clone(),
            target: url,
            item_type: ItemType::Web,
            keywords: format!("{} web search 搜索", engine.prefix),
            pinned: false,
            provider_id: self.id().to_string(),
            score: 1100,
            copy_value: None,
            icon_path: None,
        }]
    }
}
