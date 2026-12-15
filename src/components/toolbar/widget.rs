//! Toolbar: "File", "Zoom", and "Layout" dropdown menus, styled to look
//! like a native menu bar.

use iced::widget::{button, column, container, mouse_area, row, rule, text, toggler};
use iced::{Alignment, Element, Length, Padding};

use crate::app::{Message, OpenMessage, SettingsMessage, ToolbarMessage, ViewerMessage};
use crate::config::{SlideshowConfig, SortKey, ZoomMode};
use crate::ui::{icons, theme};

/// Layout visibility state passed into dropdown rendering.
#[derive(Debug, Clone, Copy)]
pub struct LayoutVisibility {
    pub show_filmstrip: bool,
    pub show_slider: bool,
    pub show_footer: bool,
    pub show_info: bool,
    pub show_checkerboard: bool,
}

/// Which toolbar dropdown is currently open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMenu {
    File,
    Zoom,
    Sort,
    Layout,
    Playback,
}

/// Render just the menu bar row (always visible at the top).
pub fn menu_bar<'a>(open_menu: Option<OpenMenu>) -> Element<'a, Message> {
    let tab = |label: &'a str, menu: OpenMenu, msg: Message| {
        button(text(label).size(13))
            .on_press(msg)
            .padding([4, 10])
            .style(if open_menu == Some(menu) {
                theme::menu_tab_active
            } else {
                theme::menu_tab
            })
    };

    let bar = row![
        tab(
            "文件",
            OpenMenu::File,
            Message::Toolbar(ToolbarMessage::ToggleFileMenu),
        ),
        tab(
            "缩放",
            OpenMenu::Zoom,
            Message::Toolbar(ToolbarMessage::ToggleZoomMenu),
        ),
        tab(
            "排序",
            OpenMenu::Sort,
            Message::Toolbar(ToolbarMessage::ToggleSortMenu),
        ),
        tab(
            "布局",
            OpenMenu::Layout,
            Message::Toolbar(ToolbarMessage::ToggleLayoutMenu),
        ),
        tab(
            "播放",
            OpenMenu::Playback,
            Message::Toolbar(ToolbarMessage::TogglePlaybackMenu),
        ),
    ]
    .padding([2, 4]);

    container(bar)
        .width(Length::Fill)
        .style(theme::surface)
        .into()
}

/// Render the dropdown panel if a menu is open.
/// This is meant to be layered ON TOP of the content via a `Stack`.
///
/// Returns `None` if no menu is open.
pub struct DropdownState<'a> {
    pub open_menu: Option<OpenMenu>,
    pub current_zoom_mode: ZoomMode,
    pub layout_vis: LayoutVisibility,
    pub light_theme: bool,
    pub nearest_neighbor: bool,
    pub sort_key: SortKey,
    pub sort_desc: bool,
    pub playing: bool,
    pub slideshow: &'a SlideshowConfig,
}

pub fn dropdown<'a>(state: DropdownState<'_>) -> Option<Element<'a, Message>> {
    let DropdownState {
        open_menu,
        current_zoom_mode,
        layout_vis,
        light_theme,
        nearest_neighbor,
        sort_key,
        sort_desc,
        playing,
        slideshow,
    } = state;
    let open = open_menu?;

    let keep_open = |panel: Element<'a, Message>| -> Element<'a, Message> {
        mouse_area(panel)
            .on_press(Message::Toolbar(ToolbarMessage::KeepMenuOpen))
            .into()
    };

    // A plain action item: label only, aligned with checkable items.
    let item = |label: &str, msg: Message| {
        button(text(label.to_string()).size(13))
            .on_press(msg)
            .padding([6, 12])
            .width(Length::Fill)
            .style(theme::menu_item)
    };

    // A checkable item: a fixed-width checkmark slot keeps labels aligned
    // whether or not the entry is selected.
    let checkable = |label: &str, selected: bool, msg: Message| {
        let check = icons::check_lg()
            .size(12)
            .width(Length::Fixed(18.0))
            .style(theme::check_indicator(selected));
        let content = row![check, text(label.to_string()).size(13)]
            .spacing(4)
            .align_y(Alignment::Center);
        button(content)
            .on_press(msg)
            .padding([6, 12])
            .width(Length::Fill)
            .style(theme::menu_item)
    };

    match open {
        OpenMenu::File => {
            let panel = container(
                column![
                    item("打开…", Message::Open(OpenMessage::OpenFile)),
                    item("关闭", Message::Open(OpenMessage::CloseFile)),
                    rule::horizontal(1),
                    item("设置…", Message::Settings(SettingsMessage::Open)),
                    rule::horizontal(1),
                    item("退出", Message::Open(OpenMessage::Quit)),
                ]
                .width(160),
            )
            .padding(Padding::from(4))
            .style(theme::panel);

            let positioned = container(keep_open(panel.into())).padding(Padding {
                top: 2.0,
                right: 0.0,
                bottom: 0.0,
                left: 6.0,
            });

            Some(positioned.into())
        }
        OpenMenu::Zoom => {
            let mut items: Vec<Element<'a, Message>> = Vec::new();
            for &mode in ZoomMode::ALL {
                items.push(
                    checkable(
                        mode.label(),
                        mode == current_zoom_mode,
                        Message::Toolbar(ToolbarMessage::SetZoomMode(mode)),
                    )
                    .into(),
                );
            }
            items.push(rule::horizontal(1).into());
            items.push(
                checkable(
                    "最近邻缩放",
                    nearest_neighbor,
                    Message::Toolbar(ToolbarMessage::ToggleNearestNeighbor),
                )
                .into(),
            );

            let panel = container(column(items).spacing(1).width(200))
                .padding(Padding::from(4))
                .style(theme::panel);

            let positioned = container(keep_open(panel.into())).padding(Padding {
                top: 2.0,
                right: 0.0,
                bottom: 0.0,
                left: 52.0,
            });

            Some(positioned.into())
        }
        OpenMenu::Sort => {
            let mut items: Vec<Element<'a, Message>> = Vec::new();
            for &key in SortKey::ALL {
                items.push(
                    checkable(
                        key.label(),
                        key == sort_key,
                        Message::Toolbar(ToolbarMessage::SetSortKey(key)),
                    )
                    .into(),
                );
            }
            items.push(rule::horizontal(1).into());
            items.push(
                checkable(
                    "降序",
                    sort_desc,
                    Message::Toolbar(ToolbarMessage::ToggleSortDirection),
                )
                .into(),
            );

            let panel = container(column(items).spacing(1).width(180))
                .padding(Padding::from(4))
                .style(theme::panel);

            let positioned = container(keep_open(panel.into())).padding(Padding {
                top: 2.0,
                right: 0.0,
                bottom: 0.0,
                left: 100.0,
            });

            Some(positioned.into())
        }
        OpenMenu::Layout => {
            let toggle = |label: &'a str, active: bool, msg: fn(bool) -> Message| {
                toggler(active)
                    .label(label)
                    .on_toggle(msg)
                    .size(16)
                    .text_size(13)
            };

            let panel = container(
                column![
                    toggle("缩略图条", layout_vis.show_filmstrip, |_| {
                        Message::Toolbar(ToolbarMessage::ToggleFilmstrip)
                    }),
                    toggle("进度滑块", layout_vis.show_slider, |_| {
                        Message::Toolbar(ToolbarMessage::ToggleSlider)
                    }),
                    toggle("状态栏", layout_vis.show_footer, |_| {
                        Message::Toolbar(ToolbarMessage::ToggleFooter)
                    }),
                    toggle("信息面板", layout_vis.show_info, |_| {
                        Message::Viewer(ViewerMessage::ToggleInfo)
                    }),
                    toggle("棋盘格背景", layout_vis.show_checkerboard, |_| {
                        Message::Viewer(ViewerMessage::ToggleCheckerboard)
                    }),
                    toggle("浅色主题", light_theme, |_| {
                        Message::Toolbar(ToolbarMessage::ToggleTheme)
                    }),
                ]
                .spacing(6)
                .padding([6, 12])
                .width(180),
            )
            .style(theme::panel);

            // Position under the "布局" tab.
            let positioned = container(keep_open(panel.into())).padding(Padding {
                top: 2.0,
                right: 0.0,
                bottom: 0.0,
                left: 144.0,
            });

            Some(positioned.into())
        }
        OpenMenu::Playback => {
            let mut items: Vec<Element<'a, Message>> = Vec::new();
            items.push(
                item(
                    if playing { "暂停播放" } else { "开始播放" },
                    Message::Toolbar(ToolbarMessage::SlideshowToggle),
                )
                .into(),
            );
            items.push(rule::horizontal(1).into());
            items.push(
                checkable(
                    "随机播放",
                    slideshow.random,
                    Message::Toolbar(ToolbarMessage::SlideshowToggleRandom),
                )
                .into(),
            );
            items.push(
                checkable(
                    "循环播放",
                    slideshow.looping,
                    Message::Toolbar(ToolbarMessage::SlideshowToggleLoop),
                )
                .into(),
            );
            items.push(rule::horizontal(1).into());
            for &secs in &[2u64, 3, 5, 10] {
                items.push(
                    checkable(
                        &format!("每 {secs} 秒"),
                        slideshow.interval_secs == secs,
                        Message::Toolbar(ToolbarMessage::SlideshowSetInterval(secs)),
                    )
                    .into(),
                );
            }

            let panel = container(column(items).spacing(1).width(180))
                .padding(Padding::from(4))
                .style(theme::panel);

            // Position under the "播放" tab.
            let positioned = container(keep_open(panel.into())).padding(Padding {
                top: 2.0,
                right: 0.0,
                bottom: 0.0,
                left: 192.0,
            });

            Some(positioned.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{SlideshowConfig, SortKey, ZoomMode};
    use iced_test::simulator;

    fn vis() -> LayoutVisibility {
        LayoutVisibility {
            show_filmstrip: true,
            show_slider: true,
            show_footer: true,
            show_info: false,
            show_checkerboard: false,
        }
    }

    fn open(menu: OpenMenu) -> Element<'static, Message> {
        dropdown(DropdownState {
            open_menu: Some(menu),
            current_zoom_mode: ZoomMode::Auto,
            layout_vis: vis(),
            light_theme: false,
            nearest_neighbor: false,
            sort_key: SortKey::Name,
            sort_desc: true,
            playing: false,
            slideshow: &SlideshowConfig::default(),
        })
        .unwrap()
    }

    #[test]
    fn menu_bar_shows_every_tab() {
        let mut ui = simulator(menu_bar(None));
        for tab in ["文件", "缩放", "排序", "布局", "播放"] {
            assert!(ui.find(tab).is_ok(), "missing tab: {tab}");
        }
    }

    #[test]
    fn no_dropdown_without_an_open_menu() {
        assert!(
            dropdown(DropdownState {
                open_menu: None,
                current_zoom_mode: ZoomMode::Auto,
                layout_vis: vis(),
                light_theme: false,
                nearest_neighbor: false,
                sort_key: SortKey::Name,
                sort_desc: false,
                playing: false,
                slideshow: &SlideshowConfig::default(),
            })
            .is_none()
        );
    }

    #[test]
    fn file_dropdown_lists_its_actions() {
        let mut ui = simulator(open(OpenMenu::File));
        assert!(ui.find("打开…").is_ok());
        assert!(ui.find("设置…").is_ok());
        assert!(ui.find("退出").is_ok());
    }

    #[test]
    fn zoom_dropdown_offers_nearest_neighbor() {
        let mut ui = simulator(open(OpenMenu::Zoom));
        assert!(ui.find("最近邻缩放").is_ok());
    }

    #[test]
    fn sort_dropdown_offers_descending() {
        let mut ui = simulator(open(OpenMenu::Sort));
        assert!(ui.find("降序").is_ok());
    }

    #[test]
    fn layout_dropdown_builds() {
        assert!(
            dropdown(DropdownState {
                open_menu: Some(OpenMenu::Layout),
                current_zoom_mode: ZoomMode::Auto,
                layout_vis: vis(),
                light_theme: true,
                nearest_neighbor: false,
                sort_key: SortKey::Name,
                sort_desc: false,
                playing: false,
                slideshow: &SlideshowConfig::default(),
            })
            .is_some()
        );
    }
}
