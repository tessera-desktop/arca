//! Window constraints shared by browser, chooser and all file presentations.
use crate::app::UiApp;

pub const DEFAULT_SIDEBAR: f32 = 176.0;
pub const MIN_SIDEBAR: f32 = 144.0;
pub const MAX_SIDEBAR: f32 = 360.0;
pub const SPLIT: f32 = 1.0;
pub const CONTENT_PAD: f32 = 12.0;
pub const CONTROL: f32 = 32.0;
pub const BAR: f32 = 48.0;
pub const STATUS_BAR: f32 = 26.0;
pub const ROW: f32 = 36.0;
pub const ROW_GAP: f32 = 2.0;
pub const GRID_PAD: f32 = 4.0;
/// Align the address and folder summary with the inset of the file grid.
pub const PANE_INSET: f32 = CONTENT_PAD + GRID_PAD;
pub const INLINE_SIDEBAR: f32 = 720.0;
pub const TAB_BAR: f32 = 38.0;
pub const CHOOSER_HEADER: f32 = 42.0;
pub const INLINE_FORWARD: f32 = 420.0;
pub const INLINE_UP: f32 = 360.0;
pub const INLINE_FILTER: f32 = 960.0;

#[derive(Default)]
pub struct Sidebar {
    pub hidden: bool,
    pub drawer: bool,
    pub opening: bool,
}

impl UiApp {
    pub(crate) fn single_tab_window(&self) -> bool {
        self.chooser.is_none() && self.state.tabs().len() == 1
    }

    pub(crate) fn header_height(&self) -> f32 {
        if self.chooser.is_some() {
            CHOOSER_HEADER
        } else if self.state.tabs().len() > 1 {
            TAB_BAR
        } else {
            0.0
        }
    }

    pub(crate) fn sidebar_inline(&self) -> bool {
        self.viewport.0 >= INLINE_SIDEBAR && !self.sidebar.hidden
    }

    /// Shared horizontal origin for the address field and the file pane.
    pub(crate) fn pane_start(&self) -> f32 {
        if self.sidebar_inline() {
            self.sidebar_width.clamp(MIN_SIDEBAR, MAX_SIDEBAR) + SPLIT
        } else {
            0.0
        }
    }

    /// The sidebar split is an overlay and occupies no layout width.
    pub(crate) fn miller_width(&self) -> f32 {
        let sidebar = if self.sidebar_inline() {
            self.sidebar_width.clamp(MIN_SIDEBAR, MAX_SIDEBAR)
        } else {
            0.
        };
        (self.viewport.0 - sidebar).max(1.)
    }

    pub(crate) fn content_width(&self) -> f32 {
        (self.viewport.0 - self.pane_start() - CONTENT_PAD * 2.0).max(0.0)
    }

    pub(crate) fn grid_width(&self) -> f32 {
        (self.content_width() - GRID_PAD * 2.0).max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::fixture;
    #[test]
    fn resizing_keeps_the_user_preference_and_reclaims_the_entire_split() {
        let (_dir, mut app) = fixture();
        app.sidebar_width = 350.0;
        app.viewport.0 = 720.0;
        assert_eq!(app.content_width(), 345.0);
        app.viewport.0 = 719.0;
        assert_eq!(app.content_width(), 695.0);
        app.viewport.0 = 720.0;
        assert_eq!(app.grid_width(), 337.0);
        app.sidebar.hidden = true;
        assert_eq!(app.grid_width(), 688.0);
    }
}
