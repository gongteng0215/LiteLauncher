use crate::i18n::Locale;
use crate::types::{ItemType, LaunchItem};

use super::CommandProvider;

pub struct SystemCommandsProvider;

impl CommandProvider for SystemCommandsProvider {
    fn id(&self) -> &'static str {
        "system-commands"
    }

    fn catalog_items(&self, locale: Locale) -> Vec<LaunchItem> {
        match locale {
            Locale::ZhCn => vec![
                LaunchItem {
                    id: "cmd:reindex".to_string(),
                    title: "重建应用索引".to_string(),
                    subtitle: "重新扫描开始菜单与桌面快捷方式".to_string(),
                    target: "command:system:reindex".to_string(),
                    item_type: ItemType::Command,
                    keywords: "reindex refresh index 重建 索引 刷新 扫描".to_string(),
                    pinned: false,
                    provider_id: self.id().to_string(),
                    score: 0,
                    copy_value: None,
                },
                LaunchItem {
                    id: "cmd:toggle-locale".to_string(),
                    title: "切换界面语言 (中文 / English)".to_string(),
                    subtitle: "即时切换中英文显示与托盘菜单".to_string(),
                    target: "command:system:toggle-locale".to_string(),
                    item_type: ItemType::Command,
                    keywords: "language locale english chinese en zh 语言 切换 英文 中文".to_string(),
                    pinned: false,
                    provider_id: self.id().to_string(),
                    score: 0,
                    copy_value: None,
                },
                LaunchItem {
                    id: "cmd:quit".to_string(),
                    title: "退出 LiteLauncher".to_string(),
                    subtitle: "完全关闭启动器与后台托盘".to_string(),
                    target: "command:system:quit".to_string(),
                    item_type: ItemType::Command,
                    keywords: "quit exit close 退出 关闭".to_string(),
                    pinned: false,
                    provider_id: self.id().to_string(),
                    score: 0,
                    copy_value: None,
                },
            ],
            Locale::EnUs => vec![
                LaunchItem {
                    id: "cmd:reindex".to_string(),
                    title: "Rebuild App Index".to_string(),
                    subtitle: "Rescan Start Menu and Desktop shortcuts".to_string(),
                    target: "command:system:reindex".to_string(),
                    item_type: ItemType::Command,
                    keywords: "reindex refresh index 重建 索引 刷新 扫描".to_string(),
                    pinned: false,
                    provider_id: self.id().to_string(),
                    score: 0,
                    copy_value: None,
                },
                LaunchItem {
                    id: "cmd:toggle-locale".to_string(),
                    title: "Switch Language (English / 中文)".to_string(),
                    subtitle: "Toggle UI and tray language immediately".to_string(),
                    target: "command:system:toggle-locale".to_string(),
                    item_type: ItemType::Command,
                    keywords: "language locale english chinese en zh 语言 切换 英文 中文".to_string(),
                    pinned: false,
                    provider_id: self.id().to_string(),
                    score: 0,
                    copy_value: None,
                },
                LaunchItem {
                    id: "cmd:quit".to_string(),
                    title: "Quit LiteLauncher".to_string(),
                    subtitle: "Exit launcher and background tray".to_string(),
                    target: "command:system:quit".to_string(),
                    item_type: ItemType::Command,
                    keywords: "quit exit close 退出 关闭".to_string(),
                    pinned: false,
                    provider_id: self.id().to_string(),
                    score: 0,
                    copy_value: None,
                },
            ],
        }
    }
}
