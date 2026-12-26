use crate::i18n::Locale;
use crate::types::{ItemType, LaunchItem};

use super::CommandProvider;

pub struct SystemCommandsProvider;

impl CommandProvider for SystemCommandsProvider {
    fn id(&self) -> &'static str {
        "system-commands"
    }

    fn catalog_items(&self, locale: Locale) -> Vec<LaunchItem> {
        let (
            dict_t,
            dict_s,
            market_t,
            market_s,
            settings_t,
            settings_s,
            reindex_t,
            reindex_s,
            lang_t,
            lang_s,
            quit_t,
            quit_s,
        ) = match locale {
            Locale::ZhCn => (
                "离线英汉词典",
                "ECDICT 音标 / 美英真人发音 / 词形还原 / 汉英反查 / 生词本（支持 F4 划词）",
                "插件市场",
                "从 GitHub 浏览、安装、管理或导入本地插件",
                "打开设置中心",
                "外观主题、语言、搜索、置顶、开机自启与错误日志",
                "重建应用索引",
                "重新扫描开始菜单与桌面快捷方式",
                "切换界面语言 (中文 / English)",
                "即时切换中英文显示与托盘菜单",
                "退出 LiteLauncher Air",
                "完全关闭启动器与后台托盘",
            ),
            Locale::EnUs => (
                "Offline Dictionary",
                "ECDICT phonetics, US/UK pronunciation, lemmatization, Chinese reverse lookup & wordbook (F4)",
                "Plugin Marketplace",
                "Browse, install, manage GitHub plugins or load local folders",
                "Open Settings",
                "Appearance, language, search, pins, autostart, and error logs",
                "Rebuild App Index",
                "Rescan Start Menu and Desktop shortcuts",
                "Switch Language (English / 中文)",
                "Toggle UI and tray language immediately",
                "Quit LiteLauncher Air",
                "Exit launcher and background tray",
            ),
        };

        vec![
            LaunchItem {
                id: "cmd:dictionary".to_string(),
                title: dict_t.to_string(),
                subtitle: dict_s.to_string(),
                target: "command:system:dictionary".to_string(),
                item_type: ItemType::Command,
                keywords: "dictionary dict ecdict word translate 词典 字典 查词 翻译 英语 单词 cd zd fy".to_string(),
                pinned: false,
                provider_id: self.id().to_string(),
                score: 0,
                copy_value: None,
                icon_path: None,
            },
            LaunchItem {
                id: "cmd:marketplace".to_string(),
                title: market_t.to_string(),
                subtitle: market_s.to_string(),
                target: "command:system:marketplace".to_string(),
                item_type: ItemType::Command,
                keywords: "plugin marketplace store extensions 插件 市场 扩展 工具 cj sc".to_string(),
                pinned: false,
                provider_id: self.id().to_string(),
                score: 0,
                copy_value: None,
                icon_path: None,
            },
            LaunchItem {
                id: "cmd:settings".to_string(),
                title: settings_t.to_string(),
                subtitle: settings_s.to_string(),
                target: "command:system:settings".to_string(),
                item_type: ItemType::Command,
                keywords: "settings preferences config 设置 偏好 配置 sz".to_string(),
                pinned: false,
                provider_id: self.id().to_string(),
                score: 0,
                copy_value: None,
                icon_path: None,
            },
            LaunchItem {
                id: "cmd:reindex".to_string(),
                title: reindex_t.to_string(),
                subtitle: reindex_s.to_string(),
                target: "command:system:reindex".to_string(),
                item_type: ItemType::Command,
                keywords: "reindex refresh index 重建 索引 刷新 扫描".to_string(),
                pinned: false,
                provider_id: self.id().to_string(),
                score: 0,
                copy_value: None,
                icon_path: None,
            },
            LaunchItem {
                id: "cmd:toggle-locale".to_string(),
                title: lang_t.to_string(),
                subtitle: lang_s.to_string(),
                target: "command:system:toggle-locale".to_string(),
                item_type: ItemType::Command,
                keywords: "language locale english chinese en zh 语言 切换 英文 中文".to_string(),
                pinned: false,
                provider_id: self.id().to_string(),
                score: 0,
                copy_value: None,
                icon_path: None,
            },
            LaunchItem {
                id: "cmd:quit".to_string(),
                title: quit_t.to_string(),
                subtitle: quit_s.to_string(),
                target: "command:system:quit".to_string(),
                item_type: ItemType::Command,
                keywords: "quit exit close 退出 关闭".to_string(),
                pinned: false,
                provider_id: self.id().to_string(),
                score: 0,
                copy_value: None,
                icon_path: None,
            },
        ]
    }
}
