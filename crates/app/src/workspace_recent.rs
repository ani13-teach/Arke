//! Recent files live in their own tab-owned page, independently of Home.

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, Focusable, Subscription, Window, div, prelude::*,
};
use rust_i18n::t;
use std::sync::Arc;

use super::Workspace;
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::home::{HomeEvent, HomePage};
use crate::theme;

pub(super) struct RecentView {
    pub(super) view: Entity<HomePage>,
    pub(super) owner: super::pages::Owner,
    _events: Subscription,
}

impl Workspace {
    pub(super) fn recent_open(&self) -> bool {
        self.recent_page
            .as_ref()
            .is_some_and(|page| self.shows(&page.owner))
    }

    pub(super) fn open_recent(
        &mut self,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing = self.recent_page.as_ref().map(|page| page.owner.clone());
        if self.go_to_page(existing.as_ref(), window, cx) {
            return;
        }
        if new_tab {
            self.open_page_tab(window, cx);
        } else {
            self.clear_pages_here();
        }
        let shell = Arc::clone(&self.services.shell);
        let view = cx.new(|cx| HomePage::new_recent(shell, cx));
        let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
            if let HomeEvent::FileMenu { path, position } = event {
                this.open_sidebar_menu(*position, super::sidebar::file_menu(path), cx);
            } else {
                this.run_recent_event(event, window, cx);
            }
        });
        self.recent_page = Some(RecentView {
            view,
            owner: self.owner_here(new_tab, cx),
            _events: events,
        });
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(super) fn close_recent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.recent_page.take() {
            self.dismiss_page(&page.owner, window, cx);
        }
    }

    pub(super) fn run_recent_event(
        &mut self,
        event: &HomeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            HomeEvent::OpenInNewTab { path, activate } => {
                self.open_folder_tab(path.clone(), self.active + 1, *activate, window, cx);
            }
            HomeEvent::Reveal(path) => {
                let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                    return;
                };
                let parent = parent.to_path_buf();
                let name = Arc::from(name.to_string_lossy().as_ref());
                self.recent_page = None;
                self.active_view().update(cx, |view, cx| {
                    view.navigate_selecting(parent, arke_core::NavKind::New, Some(name), cx);
                });
                self.focus_active(window, cx);
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn recent_focus(&self, cx: &App) -> Option<gpui::FocusHandle> {
        self.recent_page
            .as_ref()
            .map(|page| page.view.read(cx).focus_handle(cx))
    }

    pub(super) fn recent_search_held(&self, window: &Window, cx: &App) -> bool {
        self.recent_open()
            && self
                .recent_page
                .as_ref()
                .is_some_and(|page| page.view.read(cx).recent_search_held(window, cx))
    }

    pub(super) fn recent_focus_search(&self, window: &mut Window, cx: &mut App) {
        if let Some(page) = &self.recent_page {
            page.view
                .update(cx, |view, cx| view.recent_focus_search(window, cx));
        }
    }

    pub(super) fn recent_follow_navigation(&mut self, cx: &App) {
        if self
            .recent_page
            .as_ref()
            .is_some_and(|page| !self.owner_alive(&page.owner, cx))
        {
            self.recent_page = None;
        }
    }

    pub(super) fn recent_refresh(&self, cx: &mut App) {
        if let Some(page) = &self.recent_page {
            page.view.update(cx, HomePage::reload);
        }
    }

    pub(super) fn render_recent_button(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let open = self.recent_open();
        let row = div()
            .id("open-recent")
            .debug_selector(|| "open-recent".to_owned())
            .a11y_button(t!("recent.title"))
            .h(theme::h_row_side())
            .mx(theme::s_8())
            .mb(theme::s_4())
            .px(theme::s_8())
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_8())
            .rounded(theme::r_8())
            .cursor_pointer()
            .when(open, |d| {
                d.bg(theme::selection()).text_color(theme::signal())
            })
            .when(!open, |d| {
                d.text_color(theme::text_muted())
                    .hover(|s| s.bg(theme::wash()))
            })
            .child(crate::assets::tinted(
                Icon::Clock,
                theme::icon(),
                if open {
                    theme::signal()
                } else {
                    theme::text_muted()
                },
            ))
            .child(t!("recent.title").into_owned())
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if open {
                    this.close_recent(window, cx);
                } else {
                    this.open_recent(event.modifiers().control, window, cx);
                }
            }))
            .on_mouse_down(
                gpui::MouseButton::Middle,
                cx.listener(|this, _: &gpui::MouseDownEvent, window, cx| {
                    this.open_recent(true, window, cx);
                }),
            );
        self.nav_row(
            row,
            "open-recent".into(),
            open,
            || super::sidebar_keys::NavRow {
                depth: 0,
                expanded: None,
                expand: None,
                open: std::rc::Rc::new(|this, window, cx| this.open_recent(false, window, cx)),
            },
            cx,
        )
    }

    pub(super) fn render_recent_page(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let page = self
            .recent_page
            .as_ref()
            .filter(|page| self.shows(&page.owner))?;
        Some(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(theme::h_bar())
                        .flex_none()
                        .flex()
                        .items_center()
                        .pr(theme::s_8())
                        .child(super::drag_area("recent-title-drag", cx).flex_1().h_full())
                        .child(crate::explorer::caption_buttons(window)),
                )
                .children(self.tab_strip_under_bar(window, cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .mr(theme::paper_gap())
                        .mb(theme::paper_gap())
                        .rounded(theme::r_paper())
                        .bg(theme::paper())
                        .shadow(theme::elev_2())
                        .overflow_hidden()
                        .child(page.view.clone()),
                )
                .into_any_element(),
        )
    }

    #[cfg(test)]
    pub(crate) fn open_recent_for_test(
        &mut self,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_recent(new_tab, window, cx);
    }

    #[cfg(test)]
    pub(crate) fn recent_files_for_test(&self, cx: &App) -> Option<Vec<std::path::PathBuf>> {
        self.recent_page.as_ref()?.view.read(cx).recent_for_test()
    }

    #[cfg(test)]
    pub(crate) fn recent_search_for_test(&self, query: &str, cx: &mut App) {
        if let Some(page) = &self.recent_page {
            page.view
                .update(cx, |view, cx| view.recent_search_for_test(query, cx));
        }
    }

    #[cfg(test)]
    pub(crate) fn recent_filtered_for_test(&self, cx: &App) -> Option<Vec<std::path::PathBuf>> {
        Some(
            self.recent_page
                .as_ref()?
                .view
                .read(cx)
                .filtered_recent_for_test(),
        )
    }
}
