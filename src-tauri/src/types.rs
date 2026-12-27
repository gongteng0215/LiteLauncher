use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemType {
    App,
    File,
    Folder,
    Web,
    Command,
    Plugin,
    Window,
}

impl ItemType {
    pub fn as_str(self) -> &'static str {
        match self {
            ItemType::App => "app",
            ItemType::File => "file",
            ItemType::Folder => "folder",
            ItemType::Web => "web",
            ItemType::Command => "command",
            ItemType::Plugin => "plugin",
            ItemType::Window => "window",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw {
            "app" => ItemType::App,
            "file" => ItemType::File,
            "folder" => ItemType::Folder,
            "web" => ItemType::Web,
            "command" => ItemType::Command,
            "plugin" => ItemType::Plugin,
            "window" => ItemType::Window,
            _ => ItemType::File,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub target: String,
    pub item_type: ItemType,
    pub keywords: String,
    pub pinned: bool,
    pub provider_id: String,
    pub score: i64,
    pub copy_value: Option<String>,
    pub icon_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Open,
    RunAsAdmin,
    OpenLocation,
    CopyPath,
    CopyValue,
    Pin,
    Unpin,
    CloseWindow,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteResponse {
    pub ok: bool,
    pub hide: bool,
    pub open_settings: bool,
    pub open_marketplace: bool,
    pub open_dictionary: bool,
    pub open_dictionary_query: Option<String>,
    pub open_clipboard: bool,
    pub open_plugin_id: Option<String>,
    pub message_key: Option<String>,
    pub message_detail: Option<String>,
}

impl ExecuteResponse {
    pub fn ok_hide() -> Self {
        Self {
            ok: true,
            hide: true,
            open_settings: false,
            open_marketplace: false,
            open_dictionary: false,
            open_dictionary_query: None,
            open_clipboard: false,
            open_plugin_id: None,
            message_key: None,
            message_detail: None,
        }
    }

    pub fn ok_keep(message_key: &str) -> Self {
        Self {
            ok: true,
            hide: false,
            open_settings: false,
            open_marketplace: false,
            open_dictionary: false,
            open_dictionary_query: None,
            open_clipboard: false,
            open_plugin_id: None,
            message_key: Some(message_key.to_string()),
            message_detail: None,
        }
    }

    pub fn ok_open_settings() -> Self {
        Self {
            ok: true,
            hide: false,
            open_settings: true,
            open_marketplace: false,
            open_dictionary: false,
            open_dictionary_query: None,
            open_clipboard: false,
            open_plugin_id: None,
            message_key: None,
            message_detail: None,
        }
    }

    pub fn ok_open_marketplace() -> Self {
        Self {
            ok: true,
            hide: false,
            open_settings: false,
            open_marketplace: true,
            open_dictionary: false,
            open_dictionary_query: None,
            open_clipboard: false,
            open_plugin_id: None,
            message_key: None,
            message_detail: None,
        }
    }

    pub fn ok_open_dictionary(query: Option<String>) -> Self {
        Self {
            ok: true,
            hide: false,
            open_settings: false,
            open_marketplace: false,
            open_dictionary: true,
            open_dictionary_query: query,
            open_clipboard: false,
            open_plugin_id: None,
            message_key: None,
            message_detail: None,
        }
    }

    pub fn ok_open_clipboard() -> Self {
        Self {
            ok: true,
            hide: false,
            open_settings: false,
            open_marketplace: false,
            open_dictionary: false,
            open_dictionary_query: None,
            open_clipboard: true,
            open_plugin_id: None,
            message_key: None,
            message_detail: None,
        }
    }

    pub fn ok_open_plugin(plugin_id: impl Into<String>) -> Self {
        Self {
            ok: true,
            hide: false,
            open_settings: false,
            open_marketplace: false,
            open_dictionary: false,
            open_dictionary_query: None,
            open_clipboard: false,
            open_plugin_id: Some(plugin_id.into()),
            message_key: None,
            message_detail: None,
        }
    }

    pub fn err(message_key: &str, detail: impl Into<String>) -> Self {
        Self {
            ok: false,
            hide: false,
            open_settings: false,
            open_marketplace: false,
            open_dictionary: false,
            open_dictionary_query: None,
            open_clipboard: false,
            open_plugin_id: None,
            message_key: Some(message_key.to_string()),
            message_detail: Some(detail.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub request_id: u64,
    pub cancelled: bool,
    pub items: Vec<LaunchItem>,
    pub total_indexed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeData {
    pub pinned: Vec<LaunchItem>,
    pub recent: Vec<LaunchItem>,
    pub search_history: Vec<String>,
    pub total_indexed: usize,
    pub indexing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRecord {
    pub count: i64,
    pub last_used_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorLogEntry {
    pub id: i64,
    pub source: String,
    pub message: String,
    pub detail: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinnedRecord {
    pub item_id: String,
    pub title: String,
    pub subtitle: String,
    pub target: String,
    pub item_type: ItemType,
    pub position: i64,
}
