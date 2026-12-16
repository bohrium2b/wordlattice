//! The Word Lattice application: shared by native eframe and the wasm build.

use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, ComboBox, Context, CornerRadius, Frame, Key, Layout, Margin, Response,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
};
use wordcore::clues::{parse_masks, LetterClue, Presence};
use wordcore::constraints::{Constraints, GuessFeedback};
use wordcore::dictionary::{official_answers, official_guesses, parse_words};
use wordcore::solver::{filter_words, GuessScore, RankingJob};
use wordcore::wordle::{Cell, Pattern};

use crate::state::{
    share_code_from_hash, DictionaryChoice, PuzzleData, ThemeMode, MAX_UI_WORD_LEN, MIN_WORD_LEN,
};
use crate::theme::{self, bold, medium, mono, regular, semibold, Palette};
use crate::widgets::{
    badge, brand_mark, button, card, clue_cell, divider, feedback_tile, fixed_mask, icon_button,
    mini_tiles, pattern_row, progress_bar, ButtonKind,
};

const SAVE_KEY: &str = "wordlattice.puzzle.v1";
const MAX_RANK_PAIRS: u128 = 45_000_000;
const RANK_PAIRS_PER_FRAME: usize = 1_200_000;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum InputTab {
    LetterClues,
    GuessFeedback,
}

#[derive(Clone, Debug)]
struct FeedbackRow {
    guess: String,
    cells: Vec<Option<Cell>>,
}

impl FeedbackRow {
    fn draft(guess: String, len: usize) -> Self {
        Self {
            guess,
            cells: vec![None; len],
        }
    }

    fn from_feedback(feedback: &GuessFeedback) -> Self {
        Self {
            guess: feedback.guess.clone(),
            cells: feedback.pattern.cells().into_iter().map(Some).collect(),
        }
    }

    fn is_complete(&self) -> bool {
        !self.cells.is_empty() && self.cells.iter().all(Option::is_some)
    }

    fn to_feedback(&self) -> Option<GuessFeedback> {
        let cells: Option<Vec<Cell>> = self.cells.iter().copied().collect();
        let pattern = Pattern::from_cells(&cells?).ok()?;
        Some(GuessFeedback::new(self.guess.clone(), pattern))
    }

    fn cycle_cell(cell: Option<Cell>) -> Option<Cell> {
        match cell {
            None => Some(Cell::Green),
            Some(Cell::Green) => Some(Cell::Yellow),
            Some(Cell::Yellow) => Some(Cell::Gray),
            Some(Cell::Gray) => None,
        }
    }
}

#[derive(Clone, Debug)]
struct RankState {
    job: Option<RankingJob>,
    blocked: Option<String>,
    total_guesses: usize,
    total_pairs: u128,
}

impl RankState {
    fn idle() -> Self {
        Self {
            job: None,
            blocked: None,
            total_guesses: 0,
            total_pairs: 0,
        }
    }
}

#[derive(Clone, Debug)]
struct Toast {
    message: String,
    expires_at: f64,
}

pub struct WordApp {
    data: PuzzleData,
    feedback_rows: Vec<FeedbackRow>,
    tab: InputTab,

    new_guess: String,
    new_guess_error: Option<String>,

    paste_open: bool,
    paste_text: String,
    paste_error: Option<String>,

    share_open: bool,
    import_text: String,
    share_error: Option<String>,

    custom_open: bool,
    custom_text: String,
    custom_len: usize,
    custom_error: Option<String>,

    candidates_filter: String,
    expanded_guess: Option<String>,
    toast: Option<Toast>,

    revision: u64,
    universe_revision: u64,
    derived_revision: u64,
    derived_universe_revision: u64,

    constraints: Constraints,
    candidates: Vec<String>,
    candidate_fixed_mask: u32,
    universe: Vec<String>,
    rank: RankState,
}

impl WordApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install_fonts(&cc.egui_ctx);

        let mut data = cc
            .storage
            .and_then(|storage| eframe::get_value::<PuzzleData>(storage, SAVE_KEY))
            .unwrap_or_default();
        let sane_len = (MIN_WORD_LEN..=MAX_UI_WORD_LEN).contains(&data.len);
        if !sane_len
            || (data.dictionary == DictionaryChoice::Custom && data.custom_words.is_empty())
        {
            data = PuzzleData::default();
        }
        if data.dictionary == DictionaryChoice::Custom {
            data.len = data.custom_words.first().map(String::len).unwrap_or(5);
        }

        let feedback_rows: Vec<FeedbackRow> = data
            .guesses
            .iter()
            .filter(|feedback| {
                feedback.guess.len() == data.len && feedback.pattern.len() == data.len
            })
            .map(FeedbackRow::from_feedback)
            .collect();
        let tab = if !feedback_rows.is_empty() && data.clues.is_empty() {
            InputTab::GuessFeedback
        } else {
            InputTab::LetterClues
        };

        let constraints = Constraints::build(data.len, &data.clues, &data.guesses);
        let mut app = Self {
            data,
            feedback_rows,
            tab,
            new_guess: String::new(),
            new_guess_error: None,
            paste_open: false,
            paste_text: String::new(),
            paste_error: None,
            share_open: false,
            import_text: String::new(),
            share_error: None,
            custom_open: false,
            custom_text: String::new(),
            custom_len: 5,
            custom_error: None,
            candidates_filter: String::new(),
            expanded_guess: None,
            toast: None,
            revision: 1,
            universe_revision: 1,
            derived_revision: u64::MAX,
            derived_universe_revision: u64::MAX,
            constraints,
            candidates: Vec::new(),
            candidate_fixed_mask: 0,
            universe: Vec::new(),
            rank: RankState::idle(),
        };
        app.custom_len = app.data.len;
        app.sync_guesses_from_rows();

        if let Some(code) = initial_share_code() {
            if let Ok(shared) = PuzzleData::from_share_code(&code) {
                app.apply_data(shared);
            }
        }
        theme::apply(&cc.egui_ctx, app.data.theme);
        app
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn bump_universe(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.universe_revision = self.universe_revision.wrapping_add(1);
    }

    fn apply_data(&mut self, data: PuzzleData) {
        self.feedback_rows = data
            .guesses
            .iter()
            .filter(|feedback| {
                feedback.guess.len() == data.len && feedback.pattern.len() == data.len
            })
            .map(FeedbackRow::from_feedback)
            .collect();
        self.data = data;
        self.tab = if !self.feedback_rows.is_empty() && self.data.clues.is_empty() {
            InputTab::GuessFeedback
        } else {
            InputTab::LetterClues
        };
        self.new_guess.clear();
        self.new_guess_error = None;
        self.paste_open = false;
        self.paste_error = None;
        self.share_open = false;
        self.import_text.clear();
        self.share_error = None;
        self.custom_open = false;
        self.custom_error = None;
        self.candidates_filter.clear();
        self.expanded_guess = None;
        self.custom_len = self.data.len;
        self.sync_guesses_from_rows();
        self.derived_revision = u64::MAX;
        self.derived_universe_revision = u64::MAX;
        self.bump_universe();
    }

    fn sync_guesses_from_rows(&mut self) {
        self.data.guesses = self
            .feedback_rows
            .iter()
            .filter_map(FeedbackRow::to_feedback)
            .collect();
    }

    fn load_example(&mut self, ctx: &Context) {
        self.apply_data(PuzzleData::example());
        self.notify(ctx, "Loaded the VROOM clue example");
    }

    fn notify(&mut self, ctx: &Context, message: impl Into<String>) {
        let now = ctx.input(|input| input.time);
        self.toast = Some(Toast {
            message: message.into(),
            expires_at: now + 2.4,
        });
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn answer_source(&self) -> &[String] {
        match self.data.dictionary {
            DictionaryChoice::Answers => official_answers(),
            DictionaryChoice::Guesses => official_guesses(),
            DictionaryChoice::Custom => &self.data.custom_words,
        }
    }

    fn dictionary_subtitle(&self) -> String {
        match self.data.dictionary {
            DictionaryChoice::Answers => "Wordle answers".to_owned(),
            DictionaryChoice::Guesses => "Accepted guesses".to_owned(),
            DictionaryChoice::Custom => "Custom list".to_owned(),
        }
    }

    fn ensure_derived(&mut self, ctx: &Context) {
        if self.derived_revision == self.revision
            && self.derived_universe_revision == self.universe_revision
        {
            return;
        }

        if self.derived_universe_revision != self.universe_revision {
            self.universe = match self.data.dictionary {
                DictionaryChoice::Custom => Vec::new(),
                DictionaryChoice::Answers | DictionaryChoice::Guesses => official_guesses()
                    .iter()
                    .filter(|word| word.len() == self.data.len)
                    .cloned()
                    .collect(),
            };
            self.derived_universe_revision = self.universe_revision;
        }

        if self.derived_revision != self.revision {
            let feedbacks = self.data.guesses_for_constraints();
            self.constraints = Constraints::build(self.data.len, &self.data.clues, &feedbacks);
            let candidates: Vec<String> = if self.constraints.is_possible() {
                filter_words(self.answer_source(), &self.constraints)
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            } else {
                Vec::new()
            };
            self.candidates = candidates;
            let constraints = &self.constraints;
            self.candidate_fixed_mask =
                fixed_mask(|position| constraints.fixed_letter(position), self.data.len);
            self.derived_revision = self.revision;
            self.expanded_guess = None;
            self.start_ranking();
            ctx.request_repaint();
        }
    }

    fn ranking_guess_pool(&self) -> Vec<String> {
        if self.data.remaining_only || self.data.dictionary == DictionaryChoice::Custom {
            self.candidates.clone()
        } else {
            self.universe.clone()
        }
    }

    fn start_ranking(&mut self) {
        if self.candidates.len() <= 1 {
            self.rank = RankState::idle();
            return;
        }
        let guesses = self.ranking_guess_pool();
        let pairs = guesses.len() as u128 * self.candidates.len() as u128;
        if pairs == 0 {
            self.rank = RankState::idle();
            return;
        }
        if pairs > MAX_RANK_PAIRS {
            let message = if self.data.remaining_only {
                "Too many combinations to rank at once. Add another clue or guess to narrow the remaining words."
                    .to_owned()
            } else {
                "Ranking every accepted guess is too expensive for this many answers. Switch to “Remaining words only”, or add a clue."
                    .to_owned()
            };
            self.rank = RankState {
                job: None,
                blocked: Some(message),
                total_guesses: guesses.len(),
                total_pairs: pairs,
            };
            return;
        }
        self.rank = RankState {
            job: Some(RankingJob::new(&self.candidates, &guesses, 5)),
            blocked: None,
            total_guesses: guesses.len(),
            total_pairs: pairs,
        };
    }

    fn advance_ranking(&mut self, ctx: &Context) {
        let Some(job) = self.rank.job.as_mut() else {
            return;
        };
        if job.is_done() {
            return;
        }
        job.step(RANK_PAIRS_PER_FRAME);
        if job.is_done() {
            let _ = self.rank.total_pairs;
        } else {
            ctx.request_repaint();
        }
    }

    fn handle_dropped_files(&mut self, ctx: &Context) {
        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        for file in dropped {
            let bytes = if let Some(bytes) = file.bytes {
                Some(bytes.to_vec())
            } else {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    file.path.and_then(|path| std::fs::read(path).ok())
                }
                #[cfg(target_arch = "wasm32")]
                {
                    None
                }
            };
            let Some(bytes) = bytes else { continue };
            if bytes.len() > 2_000_000 {
                self.notify(ctx, "That file is larger than 2 MB");
                continue;
            }
            match String::from_utf8(bytes) {
                Ok(text) => {
                    self.custom_text = text;
                    self.custom_len = self.data.len;
                    self.custom_error = None;
                    self.custom_open = true;
                    self.notify(ctx, "Opened the dropped word list");
                }
                Err(_) => self.notify(ctx, "That file is not readable as text"),
            }
        }
    }

    fn clear_filters(&mut self) {
        self.data.clear_inputs();
        self.feedback_rows.clear();
        self.new_guess.clear();
        self.new_guess_error = None;
        self.candidates_filter.clear();
        self.expanded_guess = None;
        self.bump();
    }

    fn set_dictionary(&mut self, choice: DictionaryChoice, ctx: &Context) {
        if choice == self.data.dictionary {
            return;
        }
        match choice {
            DictionaryChoice::Custom => {
                if self.data.custom_words.is_empty() {
                    self.custom_open = true;
                    self.custom_text.clear();
                    self.custom_len = self.data.len;
                    self.custom_error = None;
                    return;
                }
            }
            DictionaryChoice::Answers | DictionaryChoice::Guesses if self.data.len != 5 => {
                self.data.len = 5;
                self.data.clear_inputs();
                self.feedback_rows.clear();
                self.new_guess.clear();
                self.new_guess_error = None;
                self.data.custom_words.clear();
                self.candidates_filter.clear();
                self.expanded_guess = None;
                self.tab = InputTab::LetterClues;
                self.notify(ctx, "Switched to 5-letter lists and cleared the old clues");
            }
            _ => {}
        }
        self.data.dictionary = choice;
        self.candidates_filter.clear();
        self.bump_universe();
    }

    fn toggle_remaining_only(&mut self) {
        self.data.remaining_only = !self.data.remaining_only;
        self.bump();
    }
}

impl eframe::App for WordApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.handle_dropped_files(ctx);
        self.ensure_derived(ctx);
        self.advance_ranking(ctx);

        let p = theme::apply(ctx, self.data.theme);

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.background)
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt("page-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                        let total_width = ui.available_width();
                        let max_width = 1280.0;
                        let padding = ((total_width - max_width) / 2.0).clamp(16.0, 64.0) as i8;
                        Frame::new()
                            .inner_margin(Margin::symmetric(padding, 22))
                            .show(ui, |ui| {
                                self.header(ui, &p);
                                ui.add_space(16.0);
                                let width = ui.available_width();
                                if width >= 940.0 {
                                    ui.columns(2, |columns| {
                                        self.left_panel(&mut columns[0], &p);
                                        self.right_panel(&mut columns[1], &p);
                                    });
                                } else {
                                    self.left_panel(ui, &p);
                                    ui.add_space(16.0);
                                    self.right_panel(ui, &p);
                                }
                                ui.add_space(24.0);
                                self.footer(ui, &p);
                            });
                    });
            });

        self.show_paste_modal(ctx, &p);
        self.show_share_modal(ctx, &p);
        self.show_custom_modal(ctx, &p);
        self.show_toast(ctx, &p);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, SAVE_KEY, &self.data);
    }
}

// ---------------------------------------------------------------------------
// Header and footer
// ---------------------------------------------------------------------------

impl WordApp {
    fn header(&mut self, ui: &mut Ui, p: &Palette) {
        ui.horizontal(|ui| {
            brand_mark(ui, p);
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(
                    RichText::new("Word Lattice")
                        .font(semibold(23.0))
                        .color(p.text),
                );
                if ui.available_width() > 180.0 {
                    ui.label(
                        RichText::new("Clue-first Wordle workbench")
                            .font(regular(12.5))
                            .color(p.muted),
                    );
                }
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let theme_label = match self.data.theme {
                    ThemeMode::Light => "Dark",
                    ThemeMode::Dark => "Light",
                };
                if button(ui, p, ButtonKind::Ghost, theme_label, true)
                    .on_hover_text("Toggle the color theme")
                    .clicked()
                {
                    self.data.theme = self.data.theme.toggled();
                }
                if button(ui, p, ButtonKind::Secondary, "Share", true).clicked() {
                    self.share_open = true;
                    self.share_error = None;
                    self.import_text.clear();
                }
                if button(ui, p, ButtonKind::Secondary, "Example", true)
                    .on_hover_text("Load _R___ / O_OOO / M__MM / V_V_V, which leaves VROOM")
                    .clicked()
                {
                    let ctx = ui.ctx().clone();
                    self.load_example(&ctx);
                }
            });
        });
        ui.add_space(12.0);
        divider(ui, p);
    }

    fn footer(&self, ui: &mut Ui, p: &Palette) {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Runs entirely on this device.")
                    .font(regular(12.0))
                    .color(p.faint),
            );
            ui.label(RichText::new("·").font(regular(12.0)).color(p.faint));
            ui.label(
                RichText::new(format!(
                    "{} · {} words",
                    self.dictionary_subtitle(),
                    count(self.answer_source().len())
                ))
                .font(regular(12.0))
                .color(p.faint),
            );
            ui.label(RichText::new("·").font(regular(12.0)).color(p.faint));
            ui.label(
                RichText::new("Space is the grey feedback color.")
                    .font(regular(12.0))
                    .color(p.faint),
            );
        });
    }
}

// ---------------------------------------------------------------------------
// Left column: letter clues and guess feedback
// ---------------------------------------------------------------------------

impl WordApp {
    fn left_panel(&mut self, ui: &mut Ui, p: &Palette) {
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("What you know")
                        .font(semibold(20.0))
                        .color(p.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let has_input = !self.data.clues.is_empty() || !self.feedback_rows.is_empty();
                    if button(ui, p, ButtonKind::Ghost, "Reset", has_input)
                        .on_hover_text("Clear all clues and guesses")
                        .clicked()
                    {
                        self.clear_filters();
                    }
                });
            });
            ui.label(
                RichText::new("Add clues from the game. Possibilities update as you go.")
                    .font(regular(13.0))
                    .color(p.muted),
            );
            ui.add_space(10.0);

            let tab_spacing = 8.0;
            let tab_width = ((ui.available_width() - tab_spacing) / 2.0).max(120.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tab_spacing;
                let clue_tab = self.tab_button(
                    ui,
                    p,
                    &format!("Letter clues  {}", self.data.clues.len()),
                    self.tab == InputTab::LetterClues,
                    tab_width,
                );
                if clue_tab.clicked() {
                    self.tab = InputTab::LetterClues;
                }
                let guess_tab = self.tab_button(
                    ui,
                    p,
                    &format!("Guess feedback  {}", self.feedback_rows.len()),
                    self.tab == InputTab::GuessFeedback,
                    tab_width,
                );
                if guess_tab.clicked() {
                    self.tab = InputTab::GuessFeedback;
                }
            });
            ui.add_space(10.0);

            match self.tab {
                InputTab::LetterClues => self.letter_clue_tab(ui, p),
                InputTab::GuessFeedback => self.guess_feedback_tab(ui, p),
            }
        });
    }

    fn tab_button(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        label: &str,
        active: bool,
        width: f32,
    ) -> Response {
        let fill = if active { p.accent } else { p.surface_alt };
        let hover = if active {
            p.accent_hover
        } else {
            p.surface_strong
        };
        let fg = if active { p.on_accent } else { p.muted };
        let border = if active { p.accent } else { p.border };
        ui.scope(|ui| {
            let visuals = ui.visuals_mut();
            visuals.widgets.inactive.weak_bg_fill = fill;
            visuals.widgets.inactive.bg_fill = fill;
            visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border);
            visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, fg);
            visuals.widgets.hovered.weak_bg_fill = hover;
            visuals.widgets.hovered.bg_fill = hover;
            visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, border);
            visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, fg);
            visuals.widgets.active.weak_bg_fill = hover;
            visuals.widgets.active.bg_fill = hover;
            visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, fg);
            ui.add(
                egui::Button::new(RichText::new(label).font(medium(13.0)).color(fg))
                    .min_size(Vec2::new(width, 36.0))
                    .corner_radius(10),
            )
        })
        .inner
    }

    fn letter_clue_tab(&mut self, ui: &mut Ui, p: &Palette) {
        if self.data.clues.is_empty() {
            Frame::new()
                .fill(p.surface_alt)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(12)
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("No letter clues yet")
                            .font(semibold(15.0))
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(
                            "A row like _R___ says R can only sit in cell 2. Add a letter below, or paste several masks at once.",
                        )
                        .font(regular(13.0))
                        .color(p.muted),
                    );
                });
            ui.add_space(10.0);
        } else {
            let len = self.data.len;
            let mut changed = false;
            let mut remove_index = None;

            for index in 0..self.data.clues.len() {
                let clue = &mut self.data.clues[index];
                let letter = clue.display_letter();
                let mut row_changed = false;

                Frame::new()
                    .fill(p.surface_alt)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(13)
                    .inner_margin(Margin::symmetric(10, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let _ = letter_badge(ui, p, letter, 36.0);
                            ui.add_space(2.0);
                            let cell = 36.0;
                            for position in 0..len {
                                let allowed = clue.is_allowed(position);
                                let response = clue_cell(ui, p, letter, allowed, cell);
                                if response.clicked() {
                                    clue.set_allowed(position, !allowed);
                                    row_changed = true;
                                }
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(ui, p, "×", "Remove this clue").clicked() {
                                    remove_index = Some(index);
                                }
                            });
                        });
                        ui.add_space(2.0);
                        ui.horizontal_wrapped(|ui| {
                            let previous = clue.presence;
                            ComboBox::from_id_salt(("presence", index, clue.letter))
                                .selected_text(
                                    RichText::new(previous.label())
                                        .font(medium(12.0))
                                        .color(p.text),
                                )
                                .width(128.0)
                                .show_ui(ui, |ui| {
                                    for presence in [
                                        Presence::Required,
                                        Presence::ExactlyOnce,
                                        Presence::Optional,
                                        Presence::Absent,
                                    ] {
                                        ui.selectable_value(
                                            &mut clue.presence,
                                            presence,
                                            presence.label(),
                                        );
                                    }
                                });
                            if clue.presence != previous {
                                row_changed = true;
                            }
                            ui.label(
                                RichText::new(clue.presence.description())
                                    .font(regular(11.5))
                                    .color(p.muted),
                            );
                        });
                    });
                if row_changed {
                    changed = true;
                }
                ui.add_space(6.0);
            }

            if let Some(index) = remove_index {
                self.data.clues.remove(index);
                self.expanded_guess = None;
                changed = true;
            }
            if changed {
                self.bump();
            }
        }

        ui.add_space(2.0);
        ui.label(
            RichText::new("Add a letter")
                .font(semibold(12.0))
                .color(p.muted),
        );
        ui.add_space(2.0);
        let used: Vec<u8> = self.data.clues.iter().map(|clue| clue.letter).collect();
        let len = self.data.len;
        let mut to_add: Option<u8> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            for letter in b'a'..=b'z' {
                if used.contains(&letter) {
                    continue;
                }
                let label = char::from(letter.to_ascii_uppercase()).to_string();
                let response = ui
                    .add(
                        egui::Button::new(RichText::new(label).font(medium(12.5)).color(p.text))
                            .min_size(Vec2::splat(30.0))
                            .corner_radius(8),
                    )
                    .on_hover_text(format!(
                        "Add {} — starts with every cell allowed",
                        char::from(letter.to_ascii_uppercase())
                    ));
                if response.clicked() {
                    to_add = Some(letter);
                }
            }
        });
        if let Some(letter) = to_add {
            self.data.clues.push(LetterClue::new(letter, len));
            self.expanded_guess = None;
            self.bump();
        }

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if button(ui, p, ButtonKind::Secondary, "Paste masks…", true).clicked() {
                self.paste_open = true;
                self.paste_error = None;
            }
            if button(ui, p, ButtonKind::Ghost, "Load VROOM example", true).clicked() {
                let ctx = ui.ctx().clone();
                self.load_example(&ctx);
            }
        });
    }

    fn guess_feedback_tab(&mut self, ui: &mut Ui, p: &Palette) {
        ui.label(
            RichText::new("Enter a guess, then click its tiles: green → yellow → grey. A row filters once every tile is scored.")
                .font(regular(13.0))
                .color(p.muted),
        );
        ui.add_space(6.0);

        let len = self.data.len;
        let mut submit = false;
        ui.horizontal(|ui| {
            let button_width = 74.0;
            let field_width = (ui.available_width() - button_width - 8.0).max(80.0);
            let response = ui.add(
                TextEdit::singleline(&mut self.new_guess)
                    .hint_text(format!("{}-letter guess", len))
                    .char_limit(len)
                    .font(mono(15.0))
                    .desired_width(field_width)
                    .margin(Margin::symmetric(10, 9)),
            );
            if response.changed() {
                self.new_guess = self
                    .new_guess
                    .chars()
                    .filter(|character| character.is_ascii_alphabetic())
                    .map(|character| character.to_ascii_uppercase())
                    .collect();
                self.new_guess_error = None;
            }
            if response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                submit = true;
            }
            if button(ui, p, ButtonKind::Primary, "Add", true).clicked() {
                submit = true;
            }
        });
        if submit {
            let guess = self.new_guess.trim().to_ascii_lowercase();
            if guess.len() != len || !guess.bytes().all(|byte| byte.is_ascii_lowercase()) {
                self.new_guess_error = Some(format!("A guess needs exactly {len} letters."));
            } else {
                self.feedback_rows.push(FeedbackRow::draft(guess, len));
                self.new_guess.clear();
                self.new_guess_error = None;
                self.sync_guesses_from_rows();
                self.bump();
            }
        }
        if let Some(error) = &self.new_guess_error {
            ui.label(RichText::new(error).font(medium(12.0)).color(p.danger));
        }

        ui.add_space(6.0);

        if self.feedback_rows.is_empty() {
            Frame::new()
                .fill(p.surface_alt)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(12)
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("No guesses scored yet")
                            .font(semibold(15.0))
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(
                            "Add a guess above. Once its tiles are colored, every word that would have produced a different feedback pattern disappears.",
                        )
                        .font(regular(13.0))
                        .color(p.muted),
                    );
                });
            return;
        }

        let mut any_changed = false;
        let mut remove_index = None;
        let tile_size = ((ui.available_width() - 78.0 - (len.saturating_sub(1)) as f32 * 6.0)
            / len as f32)
            .clamp(28.0, 44.0);

        for index in 0..self.feedback_rows.len() {
            let row = &mut self.feedback_rows[index];
            let mut row_changed = false;

            Frame::new()
                .fill(p.surface_alt)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(13)
                .inner_margin(Margin::symmetric(10, 9))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:02}", index + 1))
                                .font(mono(11.0))
                                .color(p.faint),
                        );
                        for (position, character) in row.guess.chars().enumerate() {
                            let state = row.cells.get(position).copied().flatten();
                            let response = feedback_tile(ui, p, character, state, tile_size);
                            if response.clicked() {
                                row.cells[position] = FeedbackRow::cycle_cell(state);
                                row_changed = true;
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, "×", "Remove this guess").clicked() {
                                remove_index = Some(index);
                            }
                        });
                    });
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        if row.is_complete() {
                            badge(ui, p, "Applied", p.green_soft, p.green_text);
                            ui.label(
                                RichText::new(format!(
                                    "Filters every word whose score for “{}” differs.",
                                    row.guess
                                ))
                                .font(regular(11.5))
                                .color(p.muted),
                            );
                        } else {
                            badge(ui, p, "Draft", p.yellow_soft, p.yellow_text);
                            ui.label(
                                RichText::new("Color every tile to apply this guess.")
                                    .font(regular(11.5))
                                    .color(p.muted),
                            );
                        }
                    });
                });
            if row_changed {
                any_changed = true;
            }
            ui.add_space(6.0);
        }

        if let Some(index) = remove_index {
            self.feedback_rows.remove(index);
            any_changed = true;
        }
        if any_changed {
            self.sync_guesses_from_rows();
            self.bump();
        }
    }
}

// ---------------------------------------------------------------------------
// Right column: candidates, dictionary, and ranked guesses
// ---------------------------------------------------------------------------

impl WordApp {
    fn right_panel(&mut self, ui: &mut Ui, p: &Palette) {
        card(ui, p, |ui| {
            self.possibilities_header(ui, p);
            ui.add_space(10.0);

            if !self.constraints.issues().is_empty() {
                self.issues_view(ui, p);
                return;
            }

            if self.candidates.is_empty() {
                self.zero_candidates_view(ui, p);
                return;
            }

            if self.candidates.len() == 1 {
                self.single_candidate_view(ui, p);
                ui.add_space(14.0);
                self.ranked_guesses_view(ui, p);
                return;
            }

            self.candidate_list_view(ui, p);
            ui.add_space(14.0);
            divider(ui, p);
            ui.add_space(12.0);
            self.ranked_guesses_view(ui, p);
        });
    }

    fn possibilities_header(&mut self, ui: &mut Ui, p: &Palette) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Possibilities")
                    .font(semibold(20.0))
                    .color(p.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let selected = format!(
                    "{} · {}",
                    self.dictionary_subtitle(),
                    count(self.answer_source().len())
                );
                let mut choice = self.data.dictionary;
                let mut open_custom = false;
                ui.scope(|ui| {
                    ComboBox::from_id_salt("dictionary-choice")
                        .selected_text(RichText::new(selected).font(medium(12.0)).color(p.text))
                        .width(178.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut choice,
                                DictionaryChoice::Answers,
                                format!("Wordle answers · {}", count(official_answers().len())),
                            );
                            ui.selectable_value(
                                &mut choice,
                                DictionaryChoice::Guesses,
                                format!("Accepted guesses · {}", count(official_guesses().len())),
                            );
                            if !self.data.custom_words.is_empty() {
                                ui.selectable_value(
                                    &mut choice,
                                    DictionaryChoice::Custom,
                                    format!(
                                        "Custom list · {}",
                                        count(self.data.custom_words.len())
                                    ),
                                );
                            }
                            ui.separator();
                            if ui
                                .selectable_label(false, "Load custom word list…")
                                .clicked()
                            {
                                open_custom = true;
                            }
                        });
                });
                if open_custom {
                    self.custom_open = true;
                    self.custom_error = None;
                    self.custom_len = self.data.len;
                    if self.custom_text.is_empty() {
                        self.custom_text = self
                            .data
                            .custom_words
                            .iter()
                            .map(|word| format!("{word}\n"))
                            .collect();
                    }
                } else if choice != self.data.dictionary {
                    let ctx = ui.ctx().clone();
                    self.set_dictionary(choice, &ctx);
                }
            });
        });
        ui.add_space(2.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let count_text = count(self.candidates.len());
            ui.label(RichText::new(count_text).font(bold(36.0)).color(
                if self.constraints.is_possible() && !self.candidates.is_empty() {
                    p.accent
                } else {
                    p.muted
                },
            ));
            ui.label(
                RichText::new(if self.candidates.len() == 1 {
                    "word fits your clues"
                } else {
                    "words fit your clues"
                })
                .font(medium(14.0))
                .color(p.text),
            );
            ui.label(
                RichText::new(format!(
                    "out of {} {}",
                    count(self.answer_source().len()),
                    if self.data.dictionary == DictionaryChoice::Answers {
                        "possible answers"
                    } else {
                        "words searched"
                    }
                ))
                .font(regular(12.5))
                .color(p.muted),
            );
        });
    }

    fn issues_view(&mut self, ui: &mut Ui, p: &Palette) {
        Frame::new()
            .fill(p.danger_soft)
            .stroke(Stroke::new(1.0_f32, p.danger))
            .corner_radius(13)
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("These clues can't all be true at once")
                        .font(semibold(15.0))
                        .color(p.danger),
                );
                ui.add_space(2.0);
                for issue in self.constraints.issues() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("•").font(medium(13.0)).color(p.danger));
                        ui.add(
                            egui::Label::new(
                                RichText::new(issue).font(regular(13.0)).color(p.text),
                            )
                            .wrap(),
                        );
                    });
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Remove a clue, change a letter's presence, or check a tile's color.",
                    )
                    .font(regular(12.5))
                    .color(p.muted),
                );
            });
        ui.add_space(12.0);
        let answer_hint = format!(
            "If you expected a word, it may be missing from the {} list.",
            self.dictionary_subtitle().to_ascii_lowercase()
        );
        ui.label(
            RichText::new(answer_hint)
                .font(regular(12.5))
                .color(p.muted),
        );
    }

    fn zero_candidates_view(&mut self, ui: &mut Ui, p: &Palette) {
        Frame::new()
            .fill(p.surface_alt)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(13)
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("No word fits yet")
                        .font(semibold(15.0))
                        .color(p.text),
                );
                ui.label(
                    RichText::new(format!(
                        "Every {} word is ruled out by at least one clue. Check a letter's count or allowed cells — and remember a clue marked “Must appear” means at least once, while “Exactly once” rules out repeated letters.",
                        self.dictionary_subtitle().to_ascii_lowercase()
                    ))
                    .font(regular(13.0))
                    .color(p.muted),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if !self.candidates_filter.is_empty()
                        && button(ui, p, ButtonKind::Secondary, "Clear word filter", true).clicked()
                    {
                        self.candidates_filter.clear();
                    }
                    if self.data.dictionary == DictionaryChoice::Answers
                        && button(ui, p, ButtonKind::Secondary, "Search accepted guesses", true)
                            .on_hover_text(
                                "Accepted guesses is a wider list; it includes unusual words and may contain your answer.",
                            )
                            .clicked()
                    {
                        let ctx = ui.ctx().clone();
                        self.set_dictionary(DictionaryChoice::Guesses, &ctx);
                    }
                });
            });
    }

    fn single_candidate_view(&mut self, ui: &mut Ui, p: &Palette) {
        let word = self.candidates[0].clone();
        Frame::new()
            .fill(p.green_soft)
            .stroke(Stroke::new(1.0_f32, p.green_fill))
            .corner_radius(15)
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Only one word fits every clue")
                        .font(medium(13.0))
                        .color(p.green_text),
                );
                ui.add_space(4.0);
                let cell = ((ui.available_width() - 48.0) / self.data.len as f32).clamp(32.0, 50.0);
                let response =
                    mini_tiles(ui, p, &word, cell, (cell * 0.11).clamp(5.0, 8.0), 0, true);
                if response.clicked() {
                    ui.ctx().copy_text(word.to_ascii_uppercase());
                    let ctx = ui.ctx().clone();
                    self.notify(&ctx, format!("Copied {}", word.to_ascii_uppercase()));
                }
                response.on_hover_text("Click to copy the answer");
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Click the tiles to copy the word.")
                        .font(regular(12.0))
                        .color(p.green_text),
                );
            });
    }

    fn candidate_list_view(&mut self, ui: &mut Ui, p: &Palette) {
        let total = self.candidates.len();
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 40.0).max(80.0);
            let response = ui.add(
                TextEdit::singleline(&mut self.candidates_filter)
                    .hint_text("Filter words, e.g. _r___")
                    .font(mono(12.5))
                    .desired_width(width)
                    .margin(Margin::symmetric(9, 6)),
            );
            if response.changed() {
                self.candidates_filter = self
                    .candidates_filter
                    .chars()
                    .filter(|character| {
                        character.is_ascii_alphabetic() || *character == '_' || *character == '-'
                    })
                    .map(|character| character.to_ascii_lowercase())
                    .collect();
            }
            let clear = icon_button(ui, p, "×", "Clear the word filter");
            if clear.clicked() {
                self.candidates_filter.clear();
            }
        });

        let filter = self.candidates_filter.clone();
        let filtered: Vec<&String> = self
            .candidates
            .iter()
            .filter(|word| template_matches(word, &filter))
            .collect();

        if filtered.len() != total {
            ui.label(
                RichText::new(format!(
                    "Showing {} of {} candidates. The filter only changes this list, not the solver.",
                    count(filtered.len()),
                    count(total)
                ))
                .font(regular(11.5))
                .color(p.muted),
            );
        }

        if filtered.is_empty() {
            Frame::new()
                .fill(p.surface_alt)
                .corner_radius(11)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("No candidate matches that word filter.")
                            .font(regular(13.0))
                            .color(p.muted),
                    );
                });
            return;
        }

        let columns = if ui.available_width() >= 360.0 { 2 } else { 1 };
        let row_height = 37.0;
        let row_count = filtered.len().div_ceil(columns);
        let max_height = if row_count <= 7 {
            row_count as f32 * row_height + 2.0
        } else {
            7.5 * row_height
        };
        let inner_width = (ui.available_width() - 14.0).max(120.0);
        let column_width = inner_width / columns as f32;
        let fixed = self.candidate_fixed_mask;
        let cell = if self.data.len <= 5 { 24.0 } else { 21.0 };
        let mut copy_word: Option<String> = None;

        ScrollArea::vertical()
            .id_salt("candidate-scroll")
            .max_height(max_height)
            .auto_shrink([false, true])
            .show_rows(ui, row_height, row_count, |ui, range| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
                for row in range {
                    ui.horizontal(|ui| {
                        for column in 0..columns {
                            let index = row * columns + column;
                            let Some(word) = filtered.get(index) else {
                                continue;
                            };
                            ui.allocate_ui_with_layout(
                                Vec2::new(column_width, row_height),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    let response = mini_tiles(ui, p, word, cell, 4.0, fixed, true);
                                    if response.clicked() {
                                        copy_word = Some((*word).clone());
                                    }
                                    response.on_hover_text("Click to copy");
                                },
                            );
                        }
                    });
                }
            });

        if let Some(word) = copy_word {
            let ctx = ui.ctx().clone();
            ctx.copy_text(word.to_ascii_uppercase());
            self.notify(&ctx, format!("Copied {}", word.to_ascii_uppercase()));
        }
    }

    fn ranked_guesses_view(&mut self, ui: &mut Ui, p: &Palette) {
        if self.candidates.len() <= 1 {
            return;
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Next guesses")
                    .font(semibold(16.0))
                    .color(p.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.data.remaining_only {
                    "Remaining words"
                } else {
                    "Any accepted guess"
                };
                if button(ui, p, ButtonKind::Secondary, label, true)
                    .on_hover_text(
                        "Switch the guess pool: every accepted guess, or only words still possible",
                    )
                    .clicked()
                {
                    self.toggle_remaining_only();
                }
            });
        });

        if let Some(message) = self.rank.blocked.clone() {
            Frame::new()
                .fill(p.surface_alt)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(12)
                .inner_margin(Margin::same(13))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Ranking is paused for this size")
                            .font(medium(13.0))
                            .color(p.text),
                    );
                    ui.label(RichText::new(message).font(regular(12.5)).color(p.muted));
                    if !self.data.remaining_only {
                        let alternative =
                            self.candidates.len() as u128 * self.candidates.len() as u128;
                        let every_guess_fits = self.universe.len() as u128
                            * self.candidates.len() as u128
                            <= MAX_RANK_PAIRS;
                        if alternative <= MAX_RANK_PAIRS
                            && !every_guess_fits
                            && button(
                                ui,
                                p,
                                ButtonKind::Secondary,
                                "Rank remaining words only",
                                true,
                            )
                            .clicked()
                        {
                            self.toggle_remaining_only();
                        }
                    }
                    ui.label(
                        RichText::new(format!(
                            "{} guesses × {} candidates = {} pairs; the limit per ranking is {}.",
                            self.rank.total_guesses,
                            self.candidates.len(),
                            count_u128(self.rank.total_pairs),
                            count_u128(MAX_RANK_PAIRS)
                        ))
                        .font(regular(11.5))
                        .color(p.faint),
                    );
                });
            return;
        }

        let Some(job) = self.rank.job.as_ref() else {
            return;
        };
        let scores: Vec<GuessScore> = job.results().to_vec();
        let processed = job.processed_guesses();
        let total_guesses = job.total_guesses();
        let done = job.is_done();
        let fraction = if total_guesses == 0 {
            1.0
        } else {
            processed as f32 / total_guesses as f32
        };

        if !done {
            ui.label(
                RichText::new(format!(
                    "Ranking {} guesses against {} words… {}%",
                    count(total_guesses),
                    count(self.candidates.len()),
                    (fraction * 100.0).round() as u32
                ))
                .font(regular(12.0))
                .color(p.muted),
            );
            progress_bar(ui, p, fraction);
            ui.add_space(2.0);
        }

        let mut expanded = self.expanded_guess.clone();
        let mut newly_clicked: Option<String> = None;
        for (rank, score) in scores.iter().enumerate() {
            let is_open = expanded.as_deref() == Some(score.guess.as_str());
            let fill = if rank == 0 {
                p.accent_soft
            } else {
                p.surface_alt
            };
            let stroke = if is_open { p.accent } else { p.border };
            Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1.0_f32, stroke))
                .corner_radius(12)
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    let narrow = ui.available_width() < 370.0;
                    if narrow {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{}", rank + 1))
                                    .font(mono(12.0))
                                    .color(if rank == 0 { p.accent } else { p.muted }),
                            );
                            let response = mini_tiles(ui, p, &score.guess, 26.0, 4.0, 0, true);
                            if response.clicked() {
                                newly_clicked = Some(score.guess.clone());
                            }
                            response.on_hover_text("Click for the feedback breakdown");
                        });
                        ui.label(
                            RichText::new(format!(
                                "{:.2} bits  ·  worst case {}  ·  expected {:.1} left",
                                score.entropy_bits, score.worst_case, score.expected_remaining
                            ))
                            .font(regular(11.5))
                            .color(p.muted),
                        );
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{}", rank + 1))
                                    .font(mono(12.0))
                                    .color(if rank == 0 { p.accent } else { p.muted }),
                            );
                            let response = mini_tiles(ui, p, &score.guess, 26.0, 4.0, 0, true);
                            if response.clicked() {
                                newly_clicked = Some(score.guess.clone());
                            }
                            response.on_hover_text("Click for the feedback breakdown");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.label(
                                        RichText::new(format!("{:.2} bits", score.entropy_bits))
                                            .font(medium(12.5))
                                            .color(p.text),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "worst {} · {:.1} left",
                                            score.worst_case, score.expected_remaining
                                        ))
                                        .font(regular(11.0))
                                        .color(p.muted),
                                    );
                                });
                            });
                        });
                    }

                    if is_open {
                        ui.add_space(5.0);
                        let mut groups = score.buckets.clone();
                        groups.sort_by(|left, right| {
                            right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0))
                        });
                        ui.label(
                            RichText::new(format!(
                                "Splits {} words into {} feedback groups. Largest:",
                                count(self.candidates.len()),
                                score.buckets.len()
                            ))
                            .font(regular(11.5))
                            .color(p.muted),
                        );
                        ui.add_space(2.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                            for (pattern, count) in groups.iter().take(8) {
                                pattern_row(ui, p, &score.guess, *pattern, 19.0);
                                ui.label(
                                    RichText::new(format!("×{count}"))
                                        .font(mono(11.0))
                                        .color(p.muted),
                                );
                            }
                            if groups.len() > 8 {
                                ui.label(
                                    RichText::new(format!("+{} more", groups.len() - 8))
                                        .font(regular(11.5))
                                        .color(p.faint),
                                );
                            }
                        });
                    }
                });
            ui.add_space(5.0);
        }

        if let Some(clicked) = newly_clicked {
            if expanded.as_deref() == Some(clicked.as_str()) {
                expanded = None;
            } else {
                expanded = Some(clicked);
            }
        }
        self.expanded_guess = expanded;

        if !scores.is_empty() {
            ui.add_space(2.0);
            ui.label(
                RichText::new(
                    "Entropy rewards guesses that split the field evenly. Worst case is the largest group a reply could leave. Tap a guess to see its groups.",
                )
                .font(regular(11.5))
                .color(p.muted),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Modals and toast
// ---------------------------------------------------------------------------

impl WordApp {
    fn show_paste_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.paste_open {
            return;
        }
        let mut open = self.paste_open;
        let mut close = false;
        egui::Window::new("Paste clue masks")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("One row per letter. Lit cells are the only cells that letter may use; cells without the letter are ruled out.")
                        .font(regular(13.0))
                        .color(p.muted),
                );
                ui.add_space(6.0);
                ui.add(
                    TextEdit::multiline(&mut self.paste_text)
                        .hint_text("_R___\nO_OOO\nM__MM\nV_V_V")
                        .font(mono(14.0))
                        .desired_rows(6)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::same(10)),
                );
                if let Some(error) = &self.paste_error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(error).font(medium(12.5)).color(p.danger));
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Rows must match the current word length. A mask with a letter in several cells sets every allowed cell for that letter; “Must appear” still allows repeats, so O_OOO accepts VROOM.",
                    )
                    .font(regular(11.5))
                    .color(p.faint),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let ready = !self.paste_text.trim().is_empty();
                    if button(ui, p, ButtonKind::Primary, "Use masks", ready).clicked() {
                        match parse_masks(&self.paste_text) {
                            Ok(clues) if clues.is_empty() => {
                                self.paste_error =
                                    Some("No masks found. Add a row such as _R___.".to_owned());
                            }
                            Ok(clues) => {
                                let mask_len = self
                                    .paste_text
                                    .lines()
                                    .map(str::trim)
                                    .find(|line| {
                                        !line.is_empty()
                                            && !line.chars().all(|character| character == '_')
                                    })
                                    .map(|line| line.chars().count())
                                    .unwrap_or(0);
                                if mask_len != self.data.len {
                                    self.paste_error = Some(format!(
                                        "Those masks are {mask_len} cells wide, but this puzzle uses {}-letter words.",
                                        self.data.len
                                    ));
                                } else {
                                    for clue in clues {
                                        if let Some(existing) = self
                                            .data
                                            .clues
                                            .iter_mut()
                                            .find(|existing| existing.letter == clue.letter)
                                        {
                                            *existing = clue;
                                        } else {
                                            self.data.clues.push(clue);
                                        }
                                    }
                                    self.paste_error = None;
                                    self.paste_open = false;
                                    close = true;
                                    self.bump();
                                    self.notify(ctx, "Clue masks added");
                                }
                            }
                            Err(error) => {
                                self.paste_error = Some(error.to_string());
                            }
                        }
                    }
                    if button(ui, p, ButtonKind::Secondary, "Example", true).clicked() {
                        self.paste_text = "_R___\nO_OOO\nM__MM\nV_V_V".to_owned();
                        self.paste_error = None;
                    }
                    if button(ui, p, ButtonKind::Ghost, "Cancel", true).clicked() {
                        close = true;
                    }
                });
            });
        self.paste_open = open && !close;
    }

    fn show_share_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.share_open {
            return;
        }
        let mut open = self.share_open;
        let mut close = false;
        let code = self.data.share_code();
        egui::Window::new("Share a puzzle")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Share these clues and guesses ({}-letter words, {} dictionary). Your theme and custom word list stay private.",
                        self.data.len,
                        self.dictionary_subtitle().to_ascii_lowercase()
                    ))
                    .font(regular(12.5))
                    .color(p.muted),
                );
                ui.add_space(6.0);
                let mut display_code = code.clone();
                ui.add(
                    TextEdit::multiline(&mut display_code)
                        .font(mono(11.5))
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .interactive(false)
                        .margin(Margin::same(9)),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if button(ui, p, ButtonKind::Primary, "Copy code", true).clicked() {
                        ctx.copy_text(code.clone());
                        self.notify(ctx, "Share code copied");
                    }
                    #[cfg(target_arch = "wasm32")]
                    if button(ui, p, ButtonKind::Secondary, "Copy link", true).clicked() {
                        let link = web_publish_share_link(&code);
                        if let Some(link) = link {
                            ctx.copy_text(link);
                            self.notify(ctx, "Share link copied");
                        }
                    }
                });
                ui.add_space(10.0);
                divider(ui, p);
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Import a puzzle")
                        .font(semibold(15.0))
                        .color(p.text),
                );
                ui.label(
                    RichText::new("Paste a share code or a Word Lattice link.")
                        .font(regular(12.5))
                        .color(p.muted),
                );
                ui.add(
                    TextEdit::multiline(&mut self.import_text)
                        .hint_text("Paste code or link here")
                        .font(mono(11.5))
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::same(9)),
                );
                if let Some(error) = &self.share_error {
                    ui.label(RichText::new(error).font(medium(12.0)).color(p.danger));
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let ready = !self.import_text.trim().is_empty();
                    if button(ui, p, ButtonKind::Primary, "Load code", ready).clicked() {
                        let raw = self.import_text.trim();
                        let code_part = raw
                            .find("#p=")
                            .and_then(|index| share_code_from_hash(&raw[index..]))
                            .unwrap_or(raw);
                        match PuzzleData::from_share_code(code_part) {
                            Ok(shared) => {
                                self.apply_data(shared);
                                close = true;
                                self.notify(ctx, "Puzzle loaded from share code");
                            }
                            Err(error) => self.share_error = Some(error),
                        }
                    }
                    if button(ui, p, ButtonKind::Ghost, "Close", true).clicked() {
                        close = true;
                    }
                });
            });
        self.share_open = open && !close;
    }

    fn show_custom_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.custom_open {
            return;
        }
        let mut open = self.custom_open;
        let mut close = false;
        let parsed = parse_words(&self.custom_text, Some(self.custom_len));
        let old_len = self.data.len;
        egui::Window::new("Use a custom word list")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(480.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Paste or drop a plain-text list: one word per line, English letters only. Comments starting with # are ignored.")
                        .font(regular(12.5))
                        .color(p.muted),
                );
                ui.add_space(6.0);
                ui.add(
                    TextEdit::multiline(&mut self.custom_text)
                        .hint_text("apple\ncrane\nvroom\n…")
                        .font(mono(13.0))
                        .desired_rows(8)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::same(10)),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Word length")
                            .font(medium(12.0))
                            .color(p.muted),
                    );
                    ComboBox::from_id_salt("custom-len")
                        .selected_text(format!("{}", self.custom_len))
                        .width(64.0)
                        .show_ui(ui, |ui| {
                            for len in MIN_WORD_LEN..=MAX_UI_WORD_LEN {
                                ui.selectable_value(&mut self.custom_len, len, format!("{len}"));
                            }
                        });
                    ui.label(
                        RichText::new(format!(
                            "{} usable · {} ignored",
                            count(parsed.words.len()),
                            parsed.rejected.len()
                        ))
                        .font(medium(12.0))
                        .color(if parsed.words.is_empty() {
                            p.danger
                        } else {
                            p.green_text
                        }),
                    );
                });
                if !parsed.rejected.is_empty() {
                    let preview: Vec<&str> = parsed
                        .rejected
                        .iter()
                        .take(3)
                        .map(String::as_str)
                        .collect();
                    ui.label(
                        RichText::new(format!(
                            "Ignored examples: {}",
                            preview.join(", ")
                        ))
                        .font(regular(11.5))
                        .color(p.muted),
                    );
                }
                if self.custom_len != old_len && (!self.data.clues.is_empty() || !self.data.guesses.is_empty()) {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "Loading a {}-letter list clears the current {}-letter clues and guesses.",
                            self.custom_len, old_len
                        ))
                        .font(medium(12.0))
                        .color(p.yellow_text),
                    );
                }
                if let Some(error) = &self.custom_error {
                    ui.label(RichText::new(error).font(medium(12.0)).color(p.danger));
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let ready = !parsed.words.is_empty();
                    if button(ui, p, ButtonKind::Primary, "Use this list", ready).clicked() {
                        let new_len = self.custom_len;
                        if new_len != self.data.len {
                            self.data.len = new_len;
                            self.data.clues.clear();
                            self.feedback_rows.clear();
                            self.data.guesses.clear();
                            self.new_guess.clear();
                            self.new_guess_error = None;
                            self.tab = InputTab::LetterClues;
                        }
                        self.data.custom_words = parsed.words.clone();
                        self.data.dictionary = DictionaryChoice::Custom;
                        self.custom_error = None;
                        self.candidates_filter.clear();
                        self.expanded_guess = None;
                        self.custom_open = false;
                        close = true;
                        self.bump_universe();
                        self.notify(
                            ctx,
                            format!("Using {} custom words", count(self.data.custom_words.len())),
                        );
                    }
                    if parsed.words.is_empty() && !self.custom_text.trim().is_empty() {
                        ui.label(
                            RichText::new("No usable words at this length yet.")
                                .font(regular(12.0))
                                .color(p.danger),
                        );
                    }
                    if button(ui, p, ButtonKind::Ghost, "Cancel", true).clicked() {
                        close = true;
                    }
                });
            });
        self.custom_open = open && !close;
    }

    fn show_toast(&mut self, ctx: &Context, p: &Palette) {
        let Some(toast) = self.toast.clone() else {
            return;
        };
        let now = ctx.input(|input| input.time);
        if now >= toast.expires_at {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::new("wordlattice-toast"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -22.0))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.text)
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(toast.message)
                                .font(medium(13.0))
                                .color(p.background),
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

// ---------------------------------------------------------------------------
// Small helpers and platform hooks
// ---------------------------------------------------------------------------

fn letter_badge(ui: &mut Ui, p: &Palette, letter: char, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        CornerRadius::same((size * 0.26).round() as u8),
        p.accent_soft,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter.to_string(),
        semibold(size * 0.48),
        p.accent,
    );
    response
}

fn count(value: usize) -> String {
    group_digits(&value.to_string())
}

fn count_u128(value: u128) -> String {
    group_digits(&value.to_string())
}

fn group_digits(digits: &str) -> String {
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(character);
    }
    formatted
}

fn template_matches(word: &str, pattern: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }
    if pattern.len() != word.len() {
        return false;
    }
    pattern
        .chars()
        .zip(word.chars())
        .all(|(expected, actual)| expected == '_' || expected == '-' || expected == actual)
}

fn initial_share_code() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let hash = web_sys::window()?.location().hash().ok()?;
        return share_code_from_hash(&hash).map(str::to_owned);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

#[cfg(target_arch = "wasm32")]
fn web_publish_share_link(code: &str) -> Option<String> {
    let window = web_sys::window()?;
    let history = window.history().ok()?;
    let fragment = format!("#p={code}");
    let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&fragment));
    window.location().href().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_filter_accepts_underscores_hyphens_and_exact_letters() {
        assert!(template_matches("crane", ""));
        assert!(template_matches("crane", "_____"));
        assert!(template_matches("crane", "cr___"));
        assert!(template_matches("crane", "_r___"));
        assert!(template_matches("crane", "-r---"));
        assert!(!template_matches("crane", "_z___"));
        assert!(!template_matches("crane", "cran"));
    }

    #[test]
    fn feedback_rows_cycle_through_every_state_and_back() {
        let mut state = None;
        for expected in [
            Some(Cell::Green),
            Some(Cell::Yellow),
            Some(Cell::Gray),
            None,
        ] {
            state = FeedbackRow::cycle_cell(state);
            assert_eq!(state, expected);
        }
    }

    #[test]
    fn only_complete_feedback_rows_become_constraints() {
        let draft = FeedbackRow::draft("crane".to_owned(), 5);
        assert!(!draft.is_complete());
        assert!(draft.to_feedback().is_none());

        let mut complete = draft;
        complete.cells = vec![Some(Cell::Gray); 5];
        assert!(complete.is_complete());
        assert_eq!(complete.to_feedback().unwrap().pattern.to_string(), "XXXXX");
    }
}
