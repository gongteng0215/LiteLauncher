use crate::i18n::Locale;
use crate::types::{ItemType, LaunchItem};

use super::CommandProvider;

pub struct LiteSnapCommandsProvider;

impl CommandProvider for LiteSnapCommandsProvider {
    fn id(&self) -> &'static str {
        "litesnap"
    }

    fn catalog_items(&self, locale: Locale) -> Vec<LaunchItem> {
        let items: &[(&str, &str, &str, &str, &str, &str)] = &[
            (
                "litesnap:capture",
                "command:litesnap:capture",
                "LiteSnap 区域截图",
                "框选截图、8 工具标注、贴图、保存与 OCR",
                "LiteSnap Capture Region",
                "Select region, annotate, pin, save, or run OCR",
            ),
            (
                "litesnap:picker",
                "command:litesnap:picker",
                "LiteSnap 屏幕取色器",
                "像素放大镜取色并复制 HEX / RGB 色值",
                "LiteSnap Color Picker",
                "Magnifier pixel color picker (HEX / RGB)",
            ),
            (
                "litesnap:pin-clipboard",
                "command:litesnap:pin-clipboard",
                "LiteSnap 贴图剪贴板图片",
                "将剪贴板中的图片置顶贴到桌面（滚轮缩放、双击关闭）",
                "LiteSnap Pin Clipboard Image",
                "Pin clipboard image on top of desktop (wheel to zoom)",
            ),
            (
                "litesnap:toggle-pins",
                "command:litesnap:toggle-pins",
                "LiteSnap 切换贴图显隐",
                "隐藏或恢复当前所有桌面贴图",
                "LiteSnap Toggle Pin Visibility",
                "Show or hide all desktop pins",
            ),
            (
                "litesnap:toggle-click-through",
                "command:litesnap:toggle-click-through",
                "LiteSnap 切换贴图穿透",
                "开启/关闭桌面贴图鼠标点击穿透",
                "LiteSnap Toggle Pin Click-Through",
                "Enable or disable mouse click-through for pins",
            ),
            (
                "litesnap:close-pins",
                "command:litesnap:close-pins",
                "LiteSnap 关闭全部贴图",
                "关闭所有置顶的桌面贴图窗口",
                "LiteSnap Close All Pins",
                "Close every pinned image window",
            ),
        ];

        let keywords_list = [
            "litesnap snap screenshot capture ocr 截图 截屏 标注 jt jp",
            "litesnap color picker eyedropper hex rgb 取色 吸管 颜色 qs",
            "litesnap pin clipboard 贴图 置顶 剪贴板 tt",
            "litesnap pin hide show toggle 贴图 隐藏 显示",
            "litesnap pin click through transparent 贴图 穿透",
            "litesnap pin close all 关闭 全部 贴图",
        ];

        items
            .iter()
            .zip(keywords_list.iter())
            .map(|(&(id, target, zh_t, zh_s, en_t, en_s), &kw)| {
                let (title, subtitle) = match locale {
                    Locale::ZhCn => (zh_t, zh_s),
                    Locale::EnUs => (en_t, en_s),
                };
                LaunchItem {
                    id: id.to_string(),
                    title: title.to_string(),
                    subtitle: subtitle.to_string(),
                    target: target.to_string(),
                    item_type: ItemType::Plugin,
                    keywords: kw.to_string(),
                    pinned: false,
                    provider_id: self.id().to_string(),
                    score: 0,
                    copy_value: None,
                    icon_path: None,
                }
            })
            .collect()
    }
}
