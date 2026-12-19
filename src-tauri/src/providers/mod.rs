pub mod calculator;
pub mod litesnap_commands;
pub mod system_commands;
pub mod web_search;

use std::collections::HashSet;

use crate::i18n::Locale;
use crate::types::LaunchItem;

pub trait CommandProvider: Send + Sync {
    fn id(&self) -> &'static str;

    fn catalog_items(&self, _locale: Locale) -> Vec<LaunchItem> {
        Vec::new()
    }

    fn query_items(&self, _query: &str, _locale: Locale) -> Vec<LaunchItem> {
        Vec::new()
    }
}

pub struct ProviderRegistry {
    providers: Vec<Box<dyn CommandProvider>>,
}

impl ProviderRegistry {
    pub fn with_defaults() -> Self {
        Self {
            providers: vec![
                Box::new(calculator::CalculatorProvider),
                Box::new(web_search::WebSearchProvider),
                Box::new(litesnap_commands::LiteSnapCommandsProvider),
                Box::new(system_commands::SystemCommandsProvider),
            ],
        }
    }

    pub fn catalog_items(&self, locale: Locale, disabled: &HashSet<String>) -> Vec<LaunchItem> {
        self.providers
            .iter()
            .filter(|p| !disabled.contains(p.id()))
            .flat_map(|p| p.catalog_items(locale))
            .collect()
    }

    pub fn query_items(
        &self,
        query: &str,
        locale: Locale,
        disabled: &HashSet<String>,
    ) -> Vec<LaunchItem> {
        self.providers
            .iter()
            .filter(|p| !disabled.contains(p.id()))
            .flat_map(|p| p.query_items(query, locale))
            .collect()
    }
}
