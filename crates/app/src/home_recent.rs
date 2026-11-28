//! Dedicated Windows recent-files view; Home keeps its shorter list.

use super::*;
use crate::text_input::InputEvent;
use arke_core::filetype::FileKind;

pub(crate) const RECENT_LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Category {
    #[default]
    All,
    Documents,
    Images,
    Media,
    Archives,
}

impl Category {
    const ALL: [Self; 5] = [
        Self::All,
        Self::Documents,
        Self::Images,
        Self::Media,
        Self::Archives,
    ];

    fn label(self) -> String {
        match self {
            Self::All => t!("recent.all_types"),
            Self::Documents => t!("recent.documents"),
            Self::Images => t!("recent.images"),
            Self::Media => t!("recent.media"),
            Self::Archives => t!("recent.archives"),
        }
        .into_owned()
    }

    fn accepts(self, kind: FileKind) -> bool {
        match self {
            Self::All => true,
            Self::Documents => matches!(
                kind,
                FileKind::Document
                    | FileKind::Spreadsheet
                    | FileKind::Presentation
                    | FileKind::Pdf
                    | FileKind::Text
            ),
            Self::Images => kind == FileKind::Image,
            Self::Media => matches!(kind, FileKind::Audio | FileKind::Video),
            Self::Archives => kind == FileKind::Archive,
        }
    }
}

pub(super) struct RecentUi {
    input: Entity<TextInput>,
    query: String,
    category: Category,
    menu: bool,
    pub(super) notice: Option<String>,
    _input_events: gpui::Subscription,
}

impl RecentUi {
    pub(super) fn new(cx: &mut Context<HomePage>) -> Self {
        let input = cx.new(|cx| TextInput::new(t!("recent.search").into_owned(), cx));
        let events = cx.subscribe(&input, |this, input, event, cx| {
            if let Some(ui) = &mut this.recent_ui {
                match event {
                    InputEvent::Changed => {
                        ui.query = input.read(cx).committed_text().to_lowercase();
                    }
                    InputEvent::Cancel => {
                        ui.query.clear();
                        input.update(cx, |input, cx| input.set_text(String::new(), cx));
                    }
                    InputEvent::Confirm => {}
                }
                this.scroll.set_offset(point(px(0.), px(0.)));
                this.selected_recent = None;
                cx.notify();
            }
        });
        Self {
            input,
            query: String::new(),
            category: Category::All,
            menu: false,
            notice: None,
            _input_events: events,
        }
    }
}

fn matches_file(file: &RecentFile, query: &str, category: Category) -> bool {
    let ext = file
        .path
        .extension()
        .map_or_default(|ext| ext.to_string_lossy().to_lowercase());
    category.accepts(kind_for_extension(&ext))
        && file
            .path
            .to_string_lossy()
            .to_lowercase()
            .contains(query.trim())
}

/// Calendar-day ordinal; comparing local dates avoids 24-hour/DST boundary errors.
fn ordinal([year, month, day, ..]: [u16; 6]) -> i32 {
    let mut year = i32::from(year);
    let month = i32::from(month);
    year -= i32::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100
        + (153 * shifted_month + 2) / 5
        + i32::from(day)
        - 1
}

fn group_for(today: Option<[u16; 6]>, used: Option<[u16; 6]>) -> usize {
    match today
        .zip(used)
        .map(|(today, used)| ordinal(today) - ordinal(used))
    {
        Some(0) => 0,
        Some(1) => 1,
        Some(2..=6) => 2,
        _ => 3,
    }
}

fn group_label(group: usize) -> String {
    match group {
        0 => t!("recent.today"),
        1 => t!("home.yesterday"),
        2 => t!("recent.week"),
        _ => t!("recent.earlier"),
    }
    .into_owned()
}

fn recent_type(path: &Path) -> String {
    let name = path
        .file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned());
    let entry = arke_core::Entry::new(name, arke_core::entry::EntryKind::File, 0, None, 0);
    arke_core::format::type_label(&entry)
}

fn cell(text: String, width: Option<Pixels>) -> gpui::Div {
    div()
        .min_w_0()
        .when_some(width, |d, w| d.w(w).flex_none())
        .when(width.is_none(), gpui::Styled::flex_1)
        .truncate()
        .child(text)
}

fn button(id: &'static str, label: String, icon: Icon, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .a11y_button(label.clone())
        .h(theme::h_ctl())
        .px(theme::s_12())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(theme::s_8())
        .rounded(theme::r_8())
        .border_1()
        .border_color(theme::line())
        .bg(if primary {
            theme::signal()
        } else {
            theme::paper()
        })
        .text_color(if primary {
            theme::on_signal()
        } else {
            theme::text()
        })
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .child(svg().path(icon.path()).size(theme::icon_sm()))
        .child(label)
}

impl HomePage {
    pub(crate) fn recent_search_held(&self, window: &Window, cx: &App) -> bool {
        self.recent_ui
            .as_ref()
            .is_some_and(|ui| ui.input.read(cx).focus_handle(cx).is_focused(window))
    }

    pub(crate) fn recent_focus_search(&self, window: &mut Window, cx: &mut App) {
        if let Some(ui) = &self.recent_ui {
            window.focus(&ui.input.read(cx).focus_handle(cx), cx);
        }
    }

    fn focus_recent_search(
        &mut self,
        _: &RecentSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.recent_focus_search(window, cx);
    }

    fn refresh_recent(&mut self, _: &RecentRefresh, _: &mut Window, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    fn filtered_recent(&self) -> Vec<RecentFile> {
        let Some(ui) = &self.recent_ui else {
            return Vec::new();
        };
        self.recent
            .as_ref()
            .into_iter()
            .flatten()
            .filter(|file| matches_file(file, &ui.query, ui.category))
            .cloned()
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn recent_search_for_test(&mut self, query: &str, cx: &mut Context<Self>) {
        if let Some(ui) = &mut self.recent_ui {
            ui.query = query.to_lowercase();
            ui.input
                .update(cx, |input, cx| input.set_text(query.to_owned(), cx));
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn filtered_recent_for_test(&self) -> Vec<PathBuf> {
        self.filtered_recent()
            .into_iter()
            .map(|file| file.path)
            .collect()
    }

    #[allow(
        clippy::too_many_lines,
        reason = "File row layout and mouse/keyboard actions kept together"
    )]
    fn recent_table_row(&self, ix: usize, file: &RecentFile, cx: &mut Context<Self>) -> AnyElement {
        let path = file.path.clone();
        let name = path
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned());
        let folder = path
            .parent()
            .map_or_default(|parent| parent.display().to_string());
        let ext = path
            .extension()
            .map_or_default(|ext| ext.to_string_lossy().to_lowercase());
        let menu_path = path.clone();
        let new_tab = path.parent().map(Path::to_path_buf);
        let row = div()
            .id(("recent-file", ix))
            .debug_selector(move || format!("recent-file-{ix}"))
            .a11y_lazy(gpui::Role::Link, || {
                crate::a11y::item_label(&name, &[&folder])
            })
            .h(theme::h_row_comfortable())
            .px(theme::s_12())
            .flex()
            .items_center()
            .gap(theme::s_12())
            .rounded(theme::r_8())
            .cursor_pointer()
            .when(self.selected_recent.as_ref() == Some(&path), |d| {
                d.bg(theme::selection())
            })
            .hover(|s| s.bg(theme::wash()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .child(kind_icon(kind_for_extension(&ext), theme::icon()))
                    .child(cell(name, None)),
            )
            .child(
                cell(folder, None)
                    .text_color(theme::text_muted())
                    .text_size(theme::fs_12()),
            )
            .child(
                cell(self.time_label(file.used), Some(theme::scaled_px(112.)))
                    .text_size(theme::fs_12()),
            )
            .child(
                cell(recent_type(&file.path), Some(theme::scaled_px(128.)))
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted()),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.selected_recent = Some(path.clone());
                this.selected_card = None;
                let launched = this.launched_recent.take();
                if recent_click_opens(crate::prefs::single_click(), event.click_count()) {
                    if event.click_count() > 1 && launched.as_ref() == Some(&path) {
                        this.launched_recent = launched;
                        return;
                    }
                    this.launched_recent = Some(path.clone());
                    this.open_file(path.clone(), cx);
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.emit(HomeEvent::FileMenu {
                        path: menu_path.clone(),
                        position: event.position,
                    });
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |_, _: &MouseDownEvent, _, cx| {
                    if let Some(path) = &new_tab {
                        cx.emit(HomeEvent::OpenInNewTab {
                            path: path.clone(),
                            activate: false,
                        });
                    }
                }),
            );
        self.key_spot(
            row,
            || {
                KeySpot::new(
                    Spot::Recent(file.path.clone()),
                    Section::Recent,
                    Open::File(file.path.clone()),
                    Some((MenuOf::File, file.path.clone())),
                )
            },
            cx,
        )
        .into_any_element()
    }

    fn recent_detail(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let file = self
            .recent
            .as_ref()?
            .iter()
            .find(|file| Some(&file.path) == self.selected_recent.as_ref())?;
        let path = file.path.clone();
        let reveal = path.clone();
        let name = path
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned());
        let ext = path
            .extension()
            .map_or_default(|ext| ext.to_string_lossy().to_lowercase());
        Some(
            div()
                .w(theme::scaled_px(250.))
                .flex_none()
                .h_full()
                .border_l_1()
                .border_color(theme::line())
                .p(theme::s_20())
                .flex()
                .flex_col()
                .gap(theme::s_16())
                .overflow_hidden()
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(t!("recent.details").into_owned()),
                )
                .child(
                    div()
                        .h(theme::scaled_px(192.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(theme::r_8())
                        .bg(theme::wash())
                        .child(kind_icon(kind_for_extension(&ext), theme::scaled_px(64.))),
                )
                .child(div().font_weight(theme::FW_STRONG).truncate().child(name))
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(recent_type(&file.path)),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .child(t!("recent.used").into_owned())
                        .child(self.time_label(file.used)),
                )
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .child(t!("recent.location").into_owned())
                        .child(
                            div().truncate().child(
                                path.parent()
                                    .map_or_default(|parent| parent.display().to_string()),
                            ),
                        ),
                )
                .child(
                    button(
                        "recent-open-file",
                        t!("menu.open").into_owned(),
                        Icon::Open,
                        true,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.open_file(path.clone(), cx),
                    )),
                )
                .child(
                    button(
                        "recent-reveal-file",
                        t!("home.reveal").into_owned(),
                        Icon::Folder,
                        false,
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(HomeEvent::Reveal(reveal.clone()));
                    })),
                )
                .into_any_element(),
        )
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Recent page layout and its filter menu in reading order"
    )]
    pub(super) fn render_recent_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = self.filtered_recent();
        let Some(ui) = &self.recent_ui else {
            return div().into_any_element();
        };
        let input = ui.input.clone();
        let category = ui.category;
        let menu_open = ui.menu;
        let notice = ui.notice.clone();
        let today = self.shell.local_parts(SystemTime::now());
        let mut rows = Vec::new();
        let mut previous = None;
        for (ix, file) in files.iter().enumerate() {
            let group = group_for(today, self.shell.local_parts(file.used));
            if previous != Some(group) {
                rows.push(
                    div()
                        .h(theme::h_row_comfortable())
                        .px(theme::s_12())
                        .flex()
                        .items_center()
                        .text_size(theme::fs_12())
                        .font_weight(theme::FW_STRONG)
                        .child(group_label(group))
                        .into_any_element(),
                );
                previous = Some(group);
            }
            rows.push(self.recent_table_row(ix, file, cx));
        }
        let empty = if !self.show_recent {
            Some(t!("recent.disabled").into_owned())
        } else if self.recent.is_none() {
            Some(t!("home.loading").into_owned())
        } else if self.recent.as_ref().is_some_and(Vec::is_empty) {
            Some(t!("home.no_recent").into_owned())
        } else if files.is_empty() {
            Some(t!("recent.no_results").into_owned())
        } else {
            None
        };
        let header = div()
            .h(theme::h_bar())
            .flex_none()
            .px(theme::s_20())
            .flex()
            .items_center()
            .gap(theme::s_12())
            .border_b_1()
            .border_color(theme::line())
            .child(
                svg()
                    .path(Icon::Clock.path())
                    .size(theme::icon())
                    .text_color(theme::signal()),
            )
            .child(div().flex_1().child(t!("recent.title").into_owned()))
            .child(
                div()
                    .w(theme::scaled_px(300.))
                    .h(theme::h_ctl())
                    .px(theme::s_12())
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .rounded(theme::r_8())
                    .border_1()
                    .border_color(theme::line())
                    .bg(theme::wash())
                    .child(
                        svg()
                            .path(Icon::Search.path())
                            .size(theme::icon_sm())
                            .text_color(theme::text_muted()),
                    )
                    .child(div().flex_1().min_w_0().child(input)),
            );
        let filters = div()
            .relative()
            .child(
                button("recent-types", category.label(), Icon::ChevronRight, false).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        if let Some(ui) = &mut this.recent_ui {
                            ui.menu = !ui.menu;
                        }
                        cx.notify();
                    }),
                ),
            )
            .when(menu_open, |d| {
                d.child(
                    gpui::deferred(
                        div()
                            .id("recent-type-menu")
                            .absolute()
                            .right_0()
                            .top(theme::h_ctl())
                            .w(theme::scaled_px(200.))
                            .p(theme::s_4())
                            .rounded(theme::r_8())
                            .bg(theme::overlay())
                            .shadow(theme::elev_float())
                            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                if let Some(ui) = &mut this.recent_ui {
                                    ui.menu = false;
                                }
                                cx.notify();
                            }))
                            .children(Category::ALL.into_iter().enumerate().map(
                                |(ix, category)| {
                                    div()
                                        .id(("recent-category", ix))
                                        .a11y_button(category.label())
                                        .h(theme::h_ctl())
                                        .px(theme::s_12())
                                        .flex()
                                        .items_center()
                                        .rounded(theme::r_8())
                                        .hover(|s| s.bg(theme::wash()))
                                        .cursor_pointer()
                                        .child(category.label())
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                if let Some(ui) = &mut this.recent_ui {
                                                    ui.category = category;
                                                    ui.menu = false;
                                                }
                                                this.selected_recent = None;
                                                this.scroll.set_offset(point(px(0.), px(0.)));
                                                cx.notify();
                                            },
                                        ))
                                },
                            )),
                    )
                    .with_priority(1),
                )
            });
        let head = div()
            .px(theme::s_24())
            .py(theme::s_24())
            .flex_none()
            .flex()
            .items_center()
            .gap(theme::s_12())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(theme::fs_24())
                            .font_weight(theme::FW_STRONG)
                            .child(t!("recent.title").into_owned()),
                    )
                    .child(
                        div()
                            .mt(theme::s_8())
                            .truncate()
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .child(t!("recent.count", count = files.len()).into_owned()),
                    ),
            )
            .child(filters)
            .child(
                button(
                    "recent-refresh",
                    t!("nav.refresh").into_owned(),
                    Icon::Refresh,
                    false,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.reload(cx))),
            );
        let columns = div()
            .h(theme::h_header())
            .flex_none()
            .mx(theme::s_16())
            .px(theme::s_12())
            .flex()
            .items_center()
            .gap(theme::s_12())
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .border_b_1()
            .border_color(theme::line())
            .child(cell(t!("recent.name").into_owned(), None))
            .child(cell(t!("recent.location").into_owned(), None))
            .child(cell(
                t!("recent.used").into_owned(),
                Some(theme::scaled_px(112.)),
            ))
            .child(cell(
                t!("recent.type").into_owned(),
                Some(theme::scaled_px(128.)),
            ));
        let list = div()
            .id("recent-list")
            .flex_1()
            .min_h_0()
            .mx(theme::s_16())
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .when_some(empty, |d, empty| {
                d.child(
                    div()
                        .p(theme::s_24())
                        .text_color(theme::text_muted())
                        .child(empty),
                )
            })
            .children(rows);
        let detail = (window.viewport_size().width >= theme::scaled_px(1100.))
            .then(|| self.recent_detail(cx))
            .flatten();
        div()
            .id("recent-page")
            .debug_selector(|| "recent-page".to_owned())
            .key_context("RecentPage")
            .track_focus(&self.focus)
            .a11y(gpui::Role::Group, t!("recent.title"))
            .on_action(cx.listener(Self::home_left))
            .on_action(cx.listener(Self::home_right))
            .on_action(cx.listener(Self::home_up))
            .on_action(cx.listener(Self::home_down))
            .on_action(cx.listener(Self::home_first))
            .on_action(cx.listener(Self::home_last))
            .on_action(cx.listener(Self::home_open))
            .on_action(cx.listener(Self::home_menu))
            .on_action(cx.listener(Self::focus_recent_search))
            .on_action(cx.listener(Self::refresh_recent))
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .when_some(notice, |d, notice| {
                d.child(
                    div()
                        .px(theme::s_24())
                        .py(theme::s_8())
                        .text_color(theme::danger())
                        .child(notice),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(head)
                            .child(columns)
                            .child(list),
                    )
                    .children(detail),
            )
            .child(
                div()
                    .h(theme::h_ctl())
                    .flex_none()
                    .px(theme::s_24())
                    .border_t_1()
                    .border_color(theme::line())
                    .flex()
                    .items_center()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(t!("recent.windows_source").into_owned()),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_names_and_parent_paths_case_insensitively() {
        let file = RecentFile {
            path: PathBuf::from(r"C:\Projects\Report.DOCX"),
            used: SystemTime::UNIX_EPOCH,
        };
        assert!(matches_file(&file, "report", Category::All));
        assert!(matches_file(&file, "projects", Category::Documents));
        assert!(!matches_file(&file, "report", Category::Images));
        assert!(!matches_file(&file, "missing", Category::All));
        assert!(matches_file(&file, "   ", Category::All));
    }

    #[test]
    fn calendar_groups_cross_month_year_and_leap_day_boundaries() {
        let date = |y, m, d| Some([y, m, d, 0, 0, 0]);
        assert_eq!(group_for(date(2026, 1, 1), date(2025, 12, 31)), 1);
        assert_eq!(group_for(date(2024, 3, 1), date(2024, 2, 29)), 1);
        assert_eq!(group_for(date(2026, 3, 1), date(2026, 2, 28)), 1);
        assert_eq!(group_for(date(2026, 3, 1), date(2026, 3, 1)), 0);
        assert_eq!(group_for(date(2026, 3, 1), date(2026, 2, 24)), 2);
        assert_eq!(group_for(date(2026, 3, 1), date(2026, 2, 22)), 3);
        assert_eq!(group_for(date(2026, 3, 1), date(2026, 3, 2)), 3);
        assert_eq!(group_for(None, date(2026, 3, 1)), 3);
    }
}
