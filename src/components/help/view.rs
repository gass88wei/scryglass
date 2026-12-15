//! Keyboard shortcut help overlay, toggled with `?`.

use iced::widget::{column, row, text};
use iced::{Element, Length};

use crate::app::{Message, ViewerMessage};
use crate::ui::theme;

const SHORTCUTS: &[(&str, &str)] = &[
    ("← → 或 A D", "上一张 / 下一张（按住滚动）"),
    ("Home / End", "第一张 / 最后一张"),
    ("滚轮或 + −", "缩放（以光标 / 画面中心为基准）"),
    ("Ctrl+0", "重置缩放"),
    ("Ctrl+1", "缩放至 100%"),
    ("双击", "重置缩放"),
    ("拖动", "放大后平移"),
    ("F 或 F11", "全屏"),
    ("I", "信息面板"),
    ("T", "工具栏"),
    ("S", "开始 / 暂停自动播放"),
    ("Shift+S", "切换随机播放"),
    ("Ctrl+C", "复制图片"),
    ("Ctrl+Shift+C", "复制文件路径"),
    ("Ctrl+O", "打开文件"),
    ("R / Shift+R", "旋转视图"),
    ("Delete", "移到回收站"),
    ("F2", "重命名"),
    ("右键", "右键菜单"),
    ("?", "本帮助"),
    ("Esc", "关闭帮助 / 退出全屏 / 关闭菜单"),
];

#[cfg(feature = "video")]
const VIDEO_SHORTCUTS: &[(&str, &str)] = &[
    ("Space", "播放 / 暂停"),
    ("↑ / ↓", "音量"),
    ("M", "静音"),
    ("J / L", "后退 / 前进 10 秒"),
    (". / ,", "下一帧 / 上一帧"),
];

/// Render the centered help card.
pub fn help_overlay<'a>() -> Element<'a, Message> {
    let mut rows = column![text("键盘快捷键").size(16)]
        .spacing(8)
        .padding(18)
        .width(Length::Fixed(520.0));
    rows = rows.push(text("通用").size(14).style(theme::accent_text));

    for &(keys, action) in SHORTCUTS {
        rows = rows.push(shortcut_row(keys, action));
    }

    #[cfg(feature = "video")]
    {
        rows = rows.push(iced::widget::rule::horizontal(1));
        rows = rows.push(text("视频").size(14).style(theme::accent_text));
        for &(keys, action) in VIDEO_SHORTCUTS {
            rows = rows.push(shortcut_row(keys, action));
        }
    }

    crate::ui::overlay_card(rows, Message::Viewer(ViewerMessage::ToggleHelp))
}

/// One key/action line in the help card.
fn shortcut_row<'a>(keys: &'a str, action: &'a str) -> Element<'a, Message> {
    row![
        text(keys).size(13).width(Length::Fixed(150.0)),
        text(action).size(13).style(theme::secondary_text),
    ]
    .spacing(12)
    .into()
}

#[cfg(test)]
mod tests {
    use super::help_overlay;
    use iced_test::simulator;

    #[test]
    fn renders_the_shortcut_list() {
        let mut ui = simulator(help_overlay());
        assert!(ui.find("键盘快捷键").is_ok());
        assert!(ui.find("通用").is_ok());
        assert!(ui.find("第一张 / 最后一张").is_ok());
    }

    #[cfg(feature = "video")]
    #[test]
    fn shows_the_video_section() {
        let mut ui = simulator(help_overlay());
        assert!(ui.find("视频").is_ok());
        assert!(ui.find("播放 / 暂停").is_ok());
    }
}
