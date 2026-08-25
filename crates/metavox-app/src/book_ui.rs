//! Book GUI screens — MC BookEditScreen + BookSignScreen (writable book)
//! and BookViewScreen + LecternScreen (written book / lectern reader).
//!
//! Layout mirrors MC: a 192×192 book panel at the top, page indicator at
//! (bg+148, bg+16), page-turn buttons at (bg+43/bg+116, bg+157), and the
//! action buttons below the panel at y = bg+194. BookEditScreen has no
//! onClose override in MC — Escape discards edits; only Done saves.

use egui::{Align, Color32, RichText};
use metavox_core::item::ItemStack;

/// MC `WritableBookContent.PAGE_EDIT_LENGTH` (1024) — per-page char limit.
pub const PAGE_EDIT_LENGTH: usize = 1024;
/// MC `WritableBookContent.MAX_PAGES` (100).
pub const MAX_PAGES: usize = 100;
/// MC `BookSignScreen` title box `setMaxLength(15)`.
pub const MAX_TITLE_LENGTH: usize = 15;

/// MC book-panel geometry (BookViewScreen / BookEditScreen constants).
const BOOK_W: f32 = 192.0;
const BOOK_H: f32 = 192.0;
const PAGE_BTN_Y: f32 = 157.0;
const PAGE_BACK_X: f32 = 43.0;
const PAGE_FWD_X: f32 = 116.0;

/// Book-panel paper tint (approximates `textures/gui/book.png`).
const BOOK_PAPER: Color32 = Color32::from_rgb(222, 210, 186);
const TEXT_BLACK: Color32 = Color32::from_rgb(20, 20, 20);
const DARK_GRAY: Color32 = Color32::from_rgb(70, 70, 70);
const BG_DARK: Color32 = Color32::from_rgb(20, 20, 20);

/// State for the writable-book editor — MC `BookEditScreen.currentPage`,
/// its page list, and the sign screen (`BookSignScreen`).
pub struct BookEditState {
    /// Page texts; `pages[current_page]` is committed from `edit_buf`
    /// every frame (MC value listener + `updatePageContent`).
    pub pages: Vec<String>,
    /// MC `BookEditScreen.currentPage`.
    pub current_page: usize,
    /// Live buffer bound to the text widget (MC `MultiLineEditBox`).
    pub edit_buf: String,
    /// On the sign screen (MC BookSignScreen).
    pub signing: bool,
    /// MC `BookSignScreen.titleValue` (max 15 chars).
    pub title: String,
}

impl Default for BookEditState {
    fn default() -> Self {
        BookEditState {
            pages: vec![String::new()],
            current_page: 0,
            edit_buf: String::new(),
            signing: false,
            title: String::new(),
        }
    }
}

impl BookEditState {
    /// MC `BookEditScreen` constructor: pages from the writable content;
    /// `if (this.pages.isEmpty()) this.pages.add("")`.
    pub fn from_book(book: &ItemStack) -> Self {
        let mut pages: Vec<String> = book
            .components
            .writable_book()
            .map(|w| w.pages.clone())
            .unwrap_or_default();
        if pages.is_empty() {
            pages.push(String::new());
        }
        let edit_buf = pages.first().cloned().unwrap_or_default();
        BookEditState {
            pages,
            current_page: 0,
            edit_buf,
            signing: false,
            title: String::new(),
        }
    }

    fn commit_page(&mut self) {
        if self.current_page < self.pages.len() {
            self.pages[self.current_page] = self.edit_buf.clone();
        }
    }
}

/// Action returned by the editor render — mirrors the packets MC sends.
pub enum BookEditAction {
    /// Keep editing.
    None,
    /// Done button — MC `saveChanges()`:
    /// `ServerboundEditBookPacket(slot, pages, Optional.empty())`.
    Save { slot: usize, pages: Vec<String> },
    /// Sign button — MC `BookSignScreen.signBook()`:
    /// `ServerboundEditBookPacket(slot, pages, Optional.of(title.trim()))`.
    Sign {
        slot: usize,
        pages: Vec<String>,
        title: String,
    },
}

/// MC `BookEditScreen.pageBack` / `pageForward` — forward on the last page
/// appends an empty page (up to `MAX_PAGES`).
pub fn edit_page_turn(state: &mut BookEditState, forward: bool) {
    state.commit_page();
    if forward {
        if state.current_page < state.pages.len().saturating_sub(1) {
            state.current_page += 1;
        } else if state.pages.len() < MAX_PAGES {
            state.pages.push(String::new());
            state.current_page += 1;
        }
    } else if state.current_page > 0 {
        state.current_page -= 1;
    }
    state.edit_buf = state.pages.get(state.current_page).cloned().unwrap_or_default();
}

/// MC `BookEditScreen.eraseEmptyTrailingPages` — drop trailing blank pages
/// before sending (both save and sign paths).
fn erase_empty_trailing(pages: &mut Vec<String>) {
    while pages.last().is_some_and(|p| p.is_empty()) {
        pages.pop();
    }
}

/// Render the writable-book editor (or its sign screen).
pub fn render_book_edit(ctx: &egui::Context, state: &mut BookEditState, slot: usize) -> BookEditAction {
    let mut action = BookEditAction::None;
    egui::CentralPanel::default()
        .frame(egui::Frame::default().fill(BG_DARK))
        .show(ctx, |ui| {
            state.commit_page();
            ui.vertical_centered(|ui| {
                ui.add_space(2.0);
                egui::Frame::default()
                    .fill(BOOK_PAPER)
                    .rounding(egui::Rounding::same(4.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.set_width(BOOK_W - 16.0);
                        let page_indicator = format!(
                            "Page {}/{}",
                            state.current_page + 1,
                            state.pages.len().max(1)
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::TOP), |ui| {
                            ui.label(RichText::new(page_indicator).color(TEXT_BLACK).size(12.0));
                        });
                        ui.add_space(4.0);
                        if state.signing {
                            render_sign_screen(ui, state, slot, &mut action);
                        } else {
                            render_edit_pages(ui, state);
                            // MC BookEditScreen.init: back button (bg+43,
                            // bg+157) hidden on the first page; the forward
                            // button is always shown and appends a page.
                            let page_row = ui
                                .with_layout(
                                    egui::Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.add_space(PAGE_BACK_X - 16.0);
                                        let back = ui
                                            .add_enabled(
                                                state.current_page > 0,
                                                egui::Button::new("<"),
                                            )
                                            .clicked();
                                        ui.add_space(PAGE_FWD_X - PAGE_BACK_X - 40.0);
                                        let fwd = ui
                                            .add(
                                                egui::Button::new(">"),
                                            )
                                            .clicked();
                                        (back, fwd)
                                    },
                                )
                                .inner;
                            if page_row.0 {
                                edit_page_turn(state, false);
                            }
                            if page_row.1 {
                                edit_page_turn(state, true);
                            }
                        }
                    });
                // MC BookEditScreen.init: Sign (w/2-100, menuControlsTop,
                // 98 wide) + Done (w/2+2, 98 wide).
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 200.0) * 0.5);
                    let sign_clicked = ui
                        .add_enabled(
                            !state.signing,
                            egui::Button::new("Sign").min_size(egui::vec2(98.0, 20.0)),
                        )
                        .clicked();
                    if sign_clicked {
                        state.signing = true;
                    }
                    if ui
                        .add(egui::Button::new("Done").min_size(egui::vec2(98.0, 20.0)))
                        .clicked()
                    {
                        let mut pages = state.pages.clone();
                        erase_empty_trailing(&mut pages);
                        action = BookEditAction::Save { slot, pages };
                    }
                });
            });
        });
    action
}

fn render_edit_pages(ui: &mut egui::Ui, state: &mut BookEditState) {
    egui::Frame::default()
        .fill(Color32::from_rgb(246, 240, 224))
        .inner_margin(egui::Margin::symmetric(6.0, 4.0))
        .show(ui, |ui| {
            ui.set_width(BOOK_W - 28.0);
            // MC MultiLineEditBox: 122×134, char limit 1024, black text.
            egui::ScrollArea::vertical()
                .max_height(134.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut state.edit_buf)
                            .char_limit(PAGE_EDIT_LENGTH)
                            .font(egui::TextStyle::Monospace)
                            .text_color(TEXT_BLACK)
                            .desired_width(BOOK_W - 40.0)
                            .desired_rows(12),
                    );
                });
        });
}

fn render_sign_screen(ui: &mut egui::Ui, state: &mut BookEditState, slot: usize, action: &mut BookEditAction) {
    ui.add_space(16.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new("Edit Book Title").color(TEXT_BLACK).strong());
        ui.add_space(2.0);
        ui.label(RichText::new("by Player").color(DARK_GRAY).size(11.0));
        ui.add_space(8.0);
        // MC EditBox: 114 wide, 20 tall, centered, no border, max 15 chars.
        let resp = ui.add(
            egui::TextEdit::singleline(&mut state.title)
                .char_limit(MAX_TITLE_LENGTH)
                .horizontal_align(Align::Center)
                .text_color(TEXT_BLACK)
                .desired_width(114.0),
        );
        ui.add_space(24.0);
        let title_ok = !state.title.trim().is_empty();
        let sign_clicked = ui
            .add_enabled(title_ok, egui::Button::new("Sign").min_size(egui::vec2(98.0, 20.0)))
            .clicked();
        let enter_confirmed = resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if sign_clicked || (title_ok && enter_confirmed) {
            let mut pages = state.pages.clone();
            erase_empty_trailing(&mut pages);
            *action = BookEditAction::Sign {
                slot,
                pages,
                title: state.title.trim().to_string(),
            };
        }
        if ui
            .add(egui::Button::new("Cancel").min_size(egui::vec2(98.0, 20.0)))
            .clicked()
        {
            state.signing = false;
        }
    });
}

/// State for the reader — MC `BookViewScreen` (written book in hand) or
/// `LecternScreen` (book on a lectern; `lectern_pos` set).
pub struct BookViewState {
    /// Some(pos) when reading a lectern book — page turns send
    /// `ServerCommand::LecternPage` and the server stays authoritative
    /// (MC `LecternScreen.sendButtonClick` 1/2/100+i).
    pub lectern_pos: Option<[i32; 3]>,
    /// The book being read (written or writable content).
    pub book: ItemStack,
    /// MC `BookViewScreen.currentPage`.
    pub current_page: usize,
    /// Page count of the displayed book.
    pub page_count: usize,
}

impl Default for BookViewState {
    fn default() -> Self {
        BookViewState {
            lectern_pos: None,
            book: ItemStack::empty(),
            current_page: 0,
            page_count: 0,
        }
    }
}

impl BookViewState {
    /// MC `BookViewScreen.BookAccess.fromItem` — written pages, else
    /// writable pages, else empty.
    pub fn from_book(book: ItemStack, lectern_pos: Option<[i32; 3]>, page: i32) -> Self {
        let pages = view_pages(&book);
        let page_count = pages.len();
        let current_page = page.clamp(0, page_count.saturating_sub(1) as i32) as usize;
        BookViewState {
            lectern_pos,
            book,
            current_page,
            page_count,
        }
    }

    pub fn page_text(&self) -> String {
        view_pages(&self.book)
            .get(self.current_page)
            .cloned()
            .unwrap_or_default()
    }
}

fn view_pages(book: &ItemStack) -> Vec<String> {
    use metavox_core::component::{ComponentType, ComponentValue};
    match book.components.get(ComponentType::WrittenBookContent) {
        Some(ComponentValue::WrittenBookContent(w)) => {
            w.pages.iter().map(|p| p.text.clone()).collect()
        }
        _ => match book.components.get(ComponentType::WritableBookContent) {
            Some(ComponentValue::WritableBookContent(w)) => w.pages.clone(),
            _ => Vec::new(),
        },
    }
}

/// Action returned by the reader render.
pub enum BookViewAction {
    None,
    /// Done button / menu close (lectern: `closeContainer`).
    Close,
    /// Take Book button (lectern only) — MC `clickMenuButton(3)`.
    TakeBook,
    /// A page turn happened (lectern: send `ServerCommand::LecternPage`
    /// with the state's current page; free book: already local).
    PageTurned,
}

/// MC `BookViewScreen.pageBack` / `pageForward` — returns true when the
/// page moved.
pub fn view_page_turn(state: &mut BookViewState, forward: bool) -> bool {
    let target = if forward {
        state.current_page + 1
    } else {
        state.current_page.saturating_sub(1)
    };
    let clamped = target.min(state.page_count.saturating_sub(1));
    if clamped != state.current_page {
        state.current_page = clamped;
        true
    } else {
        false
    }
}

/// Render the reader. `may_build` gates the lectern Take Book button
/// (MC `player.mayBuild()`); `is_lectern` selects the two-button layout.
pub fn render_book_view(
    ctx: &egui::Context,
    state: &mut BookViewState,
    may_build: bool,
    is_lectern: bool,
) -> BookViewAction {
    let mut action = BookViewAction::None;
    egui::CentralPanel::default()
        .frame(egui::Frame::default().fill(BG_DARK))
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(2.0);
                egui::Frame::default()
                    .fill(BOOK_PAPER)
                    .rounding(egui::Rounding::same(4.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.set_width(BOOK_W - 16.0);
                        let page_indicator = format!(
                            "Page {}/{}",
                            state.current_page + 1,
                            state.page_count.max(1)
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::TOP), |ui| {
                            ui.label(RichText::new(page_indicator).color(TEXT_BLACK).size(12.0));
                        });
                        ui.add_space(4.0);
                        let text = state.page_text();
                        egui::Frame::default()
                            .fill(Color32::from_rgb(246, 240, 224))
                            .inner_margin(egui::Margin::symmetric(6.0, 4.0))
                            .show(ui, |ui| {
                                ui.set_width(BOOK_W - 28.0);
                                egui::ScrollArea::vertical()
                                    .max_height(134.0)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(text).color(TEXT_BLACK),
                                            )
                                            .wrap(),
                                        );
                                    });
                            });
                        // MC BookViewScreen: back (bg+43) hidden on the first
                        // page, forward (bg+116) hidden on the last.
                        let (back, fwd) = ui
                            .with_layout(
                                egui::Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add_space(PAGE_BACK_X - 16.0);
                                    let back = ui
                                        .add_enabled(
                                            state.current_page > 0,
                                            egui::Button::new("<"),
                                        )
                                        .clicked();
                                    ui.add_space(PAGE_FWD_X - PAGE_BACK_X - 40.0);
                                    let fwd = ui
                                        .add_enabled(
                                            state.current_page + 1 < state.page_count,
                                            egui::Button::new(">"),
                                        )
                                        .clicked();
                                    (back, fwd)
                                },
                            )
                            .inner;
                        if back {
                            if view_page_turn(state, false) {
                                action = BookViewAction::PageTurned;
                            }
                        }
                        if fwd {
                            if view_page_turn(state, true) {
                                action = BookViewAction::PageTurned;
                            }
                        }
                    });
                ui.add_space(4.0);
                if is_lectern {
                    // MC LecternScreen.createMenuControls: Done (w/2-100,
                    // 98 wide) + Take Book (w/2+2, 98 wide, mayBuild only).
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 200.0) * 0.5);
                        if ui
                            .add(egui::Button::new("Done").min_size(egui::vec2(98.0, 20.0)))
                            .clicked()
                        {
                            action = BookViewAction::Close;
                        }
                        let take_clicked = ui
                            .add_enabled(
                                may_build,
                                egui::Button::new("Take Book").min_size(egui::vec2(98.0, 20.0)),
                            )
                            .clicked();
                        if take_clicked {
                            action = BookViewAction::TakeBook;
                        }
                    });
                } else {
                    if ui
                        .add(egui::Button::new("Done").min_size(egui::vec2(200.0, 20.0)))
                        .clicked()
                    {
                        action = BookViewAction::Close;
                    }
                }
            });
        });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn writable(pages: Vec<&str>) -> ItemStack {
        use metavox_core::component::{ComponentType, ComponentValue, WritableBookContentComponent};
        let mut stack = ItemStack::new(metavox_core::item::ItemId::new("minecraft:writable_book"), 1);
        stack.components.set(
            ComponentType::WritableBookContent,
            ComponentValue::WritableBookContent(WritableBookContentComponent {
                pages: pages.into_iter().map(|s| s.to_string()).collect(),
                filtered_pages: Vec::new(),
            }),
        );
        stack
    }

    fn written(pages: Vec<&str>) -> ItemStack {
        use metavox_core::component::{
            ComponentType, ComponentValue, WrittenBookContentComponent, WrittenBookPage,
        };
        let mut stack = ItemStack::new(metavox_core::item::ItemId::new("minecraft:written_book"), 1);
        stack.components.set(
            ComponentType::WrittenBookContent,
            ComponentValue::WrittenBookContent(WrittenBookContentComponent {
                title: "T".into(),
                filtered_title: None,
                author: "Player".into(),
                generation: 0,
                pages: pages
                    .into_iter()
                    .map(|p| WrittenBookPage {
                        text: p.to_string(),
                        filtered: None,
                    })
                    .collect(),
                resolved: true,
            }),
        );
        stack
    }

    #[test]
    fn edit_state_from_empty_book_starts_with_one_page() {
        // MC BookEditScreen: `if (this.pages.isEmpty()) this.pages.add("")`.
        let mut stack = ItemStack::new(metavox_core::item::ItemId::new("minecraft:writable_book"), 1);
        stack.components.set(
            metavox_core::component::ComponentType::WritableBookContent,
            metavox_core::component::ComponentValue::WritableBookContent(
                metavox_core::component::WritableBookContentComponent {
                    pages: Vec::new(),
                    filtered_pages: Vec::new(),
                },
            ),
        );
        let state = BookEditState::from_book(&stack);
        assert_eq!(state.pages, vec![String::new()]);
        assert_eq!(state.current_page, 0);
    }

    #[test]
    fn edit_page_turn_appends_only_below_max() {
        let mut stack = writable(vec!["a"]);
        // MC: forward on the last page appends an empty page (max 100).
        let mut state = BookEditState::from_book(&stack);
        assert_eq!(state.pages.len(), 1);
        edit_page_turn(&mut state, true);
        assert_eq!(state.pages.len(), 2);
        assert_eq!(state.current_page, 1);
        edit_page_turn(&mut state, false);
        assert_eq!(state.current_page, 0);
        // At MAX_PAGES the forward button stops appending.
        stack.components = {
            let mut c = stack.components.clone();
            c.set(
                metavox_core::component::ComponentType::WritableBookContent,
                metavox_core::component::ComponentValue::WritableBookContent(
                    metavox_core::component::WritableBookContentComponent {
                        pages: vec!["x".to_string(); MAX_PAGES],
                        filtered_pages: Vec::new(),
                    },
                ),
            );
            c
        };
        let mut state = BookEditState::from_book(&stack);
        state.current_page = MAX_PAGES - 1;
        edit_page_turn(&mut state, true);
        assert_eq!(state.pages.len(), MAX_PAGES);
        assert_eq!(state.current_page, MAX_PAGES - 1);
    }

    #[test]
    fn edit_commit_keeps_pages_in_sync() {
        // MC value listener: typing writes into `pages[currentPage]`.
        let mut state = BookEditState::from_book(&writable(vec!["first", "second"]));
        state.edit_buf = "edited".to_string();
        state.commit_page();
        assert_eq!(state.pages[0], "edited");
        edit_page_turn(&mut state, true);
        assert_eq!(state.edit_buf, "second");
    }

    #[test]
    fn erase_empty_trailing_pages() {
        let mut pages = vec!["a".to_string(), String::new(), String::new()];
        erase_empty_trailing(&mut pages);
        assert_eq!(pages, vec!["a".to_string()]);
        let mut pages = vec![String::new()];
        erase_empty_trailing(&mut pages);
        assert!(pages.is_empty());
    }

    #[test]
    fn view_state_pages_and_clamp() {
        let book = written(vec!["p1", "p2", "p3"]);
        let state = BookViewState::from_book(book, None, 5);
        assert_eq!(state.page_count, 3);
        assert_eq!(state.current_page, 2); // clamped to last page
        assert_eq!(state.page_text(), "p3");
    }

    #[test]
    fn view_page_turn_clamps_at_bounds() {
        let mut state = BookViewState::from_book(written(vec!["a", "b"]), None, 0);
        assert!(!view_page_turn(&mut state, false)); // already first
        assert!(view_page_turn(&mut state, true));
        assert_eq!(state.current_page, 1);
        assert!(!view_page_turn(&mut state, true)); // already last
        // Empty book: no pages, never turns.
        let mut state = BookViewState::from_book(writable(vec![]), None, 0);
        assert!(!view_page_turn(&mut state, true));
    }

    #[test]
    fn view_lectern_page_initialized_from_server() {
        let mut state = BookViewState::from_book(written(vec!["a", "b", "c", "d"]), Some([1, 64, 2]), 2);
        assert_eq!(state.lectern_pos, Some([1, 64, 2]));
        assert_eq!(state.current_page, 2);
        assert_eq!(state.page_text(), "c");
        // Server page beyond the last page is clamped (MC `setPage`).
        let state = BookViewState::from_book(written(vec!["a"]), Some([1, 64, 2]), 7);
        assert_eq!(state.current_page, 0);
    }
}
