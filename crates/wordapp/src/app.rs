//! The Word Lattice application: shared by native eframe and the wasm build.

use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, ComboBox, Context, CornerRadius, Frame, Key, Layout, Margin, Pos2, Rect,
    Response, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2,
};
use wordcore::book::{
    cached_guess, cached_recommendations, score_guess_skill, starter_rankings, starters,
    BookUniverse,
};
use wordcore::clues::{full_mask, parse_masks, LetterClue, Presence};
use wordcore::constraints::{Constraints, GuessFeedback};
use wordcore::dictionary::{official_answers, official_guesses, parse_words};
use wordcore::frequency;
use wordcore::solver::{
    classify_guess_strategy, expected_guesses_after_group, filter_words, order_scores_by_lookahead,
    rank_guesses, score_guess, GuessScore, GuessStrategy, RankingJob, LOOKAHEAD_WINDOW,
};
use wordcore::wordle::{Cell, Pattern};

use crate::icons::{icon_button, icon_button_sized, panel_icon_button, Icon};
use crate::state::{
    share_code_from_hash, DictionaryChoice, PuzzleData, ThemeMode, MAX_UI_WORD_LEN, MIN_WORD_LEN,
};
use crate::theme::{
    self, display, display_semibold, medium, mono, mono_bold, regular, semibold, Palette,
};
use crate::widgets::{
    brand_mark, button, card, clue_cell, divider, expected_guesses_bar, feedback_tile, fixed_mask,
    lattice_panel, lattice_tiles, luck_bar, mini_tiles, page_grid_shape, panel_button,
    panel_mini_tiles, panel_progress_bar, pattern_row, skill_bar, strategy_chip, ButtonKind,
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
    cells: Vec<Cell>,
    /// Cells still following automatic deductions from clues and other guesses.
    auto: Vec<bool>,
}

impl FeedbackRow {
    fn draft(guess: String, len: usize) -> Self {
        Self {
            guess,
            cells: vec![Cell::Gray; len],
            auto: vec![true; len],
        }
    }

    fn from_feedback(feedback: &GuessFeedback) -> Self {
        let cells = feedback.pattern.cells();
        let auto = vec![false; cells.len()];
        Self {
            guess: feedback.guess.clone(),
            cells,
            auto,
        }
    }

    fn to_feedback(&self) -> Option<GuessFeedback> {
        let pattern = Pattern::from_cells(&self.cells).ok()?;
        Some(GuessFeedback::new(self.guess.clone(), pattern))
    }

    fn cycle_cell(cell: Cell) -> Cell {
        match cell {
            Cell::Gray => Cell::Yellow,
            Cell::Yellow => Cell::Green,
            Cell::Green => Cell::Gray,
        }
    }
}

#[derive(Clone, Debug)]
struct DerivedClue {
    clue: LetterClue,
    /// Cells fixed to this letter by guess feedback.
    fixed: u32,
}

#[derive(Clone, Debug)]
struct RankState {
    job: Option<RankingJob>,
    blocked: Option<String>,
    total_guesses: usize,
    total_pairs: u128,
    lookahead_scores: Option<Vec<GuessScore>>,
    cached_scores: Vec<GuessScore>,
}

impl RankState {
    fn idle() -> Self {
        Self {
            job: None,
            blocked: None,
            total_guesses: 0,
            total_pairs: 0,
            lookahead_scores: None,
            cached_scores: Vec::new(),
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

    help_open: bool,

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
    info_open: Option<String>,
    info_anchor: Option<Rect>,
    row_scores: Vec<RowScore>,
    toast: Option<Toast>,

    revision: u64,
    universe_revision: u64,
    derived_revision: u64,
    derived_universe_revision: u64,

    constraints: Constraints,
    candidates: Vec<String>,
    /// Remaining candidates that are common enough to count as likely answers.
    likely_candidates: Vec<String>,
    candidate_fixed_mask: u32,
    /// Answers mode switched to likely accepted guesses because the official
    /// answer list left other likely answers possible.
    likely_overridden: bool,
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
            help_open: false,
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
            info_open: None,
            info_anchor: None,
            row_scores: Vec::new(),
            toast: None,
            revision: 1,
            universe_revision: 1,
            derived_revision: u64::MAX,
            derived_universe_revision: u64::MAX,
            constraints,
            candidates: Vec::new(),
            likely_candidates: Vec::new(),
            candidate_fixed_mask: 0,
            likely_overridden: false,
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
        self.help_open = false;
        self.paste_open = false;
        self.paste_error = None;
        self.share_open = false;
        self.import_text.clear();
        self.share_error = None;
        self.custom_open = false;
        self.custom_error = None;
        self.candidates_filter.clear();
        self.expanded_guess = None;
        self.info_open = None;
        self.info_anchor = None;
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

    /// Letter clues implied by the current guess feedback, for display in the Letter clues tab.
    fn feedback_clues(&self) -> Vec<DerivedClue> {
        let feedbacks: Vec<GuessFeedback> = self
            .feedback_rows
            .iter()
            .filter_map(FeedbackRow::to_feedback)
            .collect();
        derive_feedback_clues(self.data.len, &feedbacks)
    }

    /// Fill cells that the clues and the other guesses already decide.
    fn recompute_auto_fills(&mut self) -> bool {
        if self.feedback_rows.is_empty() {
            return false;
        }
        let len = self.data.len;
        let clues = self.data.clues.clone();
        let mut changed = false;
        for index in 0..self.feedback_rows.len() {
            let others: Vec<GuessFeedback> = self
                .feedback_rows
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .filter_map(|(_, row)| row.to_feedback())
                .collect();
            let constraints = Constraints::build(len, &clues, &others);
            let row = &mut self.feedback_rows[index];
            let letters = row.guess.as_bytes();
            for position in 0..len.min(row.cells.len()) {
                if !row.auto.get(position).copied().unwrap_or(false) {
                    continue;
                }
                let Some(&letter) = letters.get(position) else {
                    continue;
                };
                let next = deduced_cell(&constraints, len, position, letter).unwrap_or(Cell::Gray);
                if row.cells[position] != next {
                    row.cells[position] = next;
                    changed = true;
                }
            }
        }
        if changed {
            self.sync_guesses_from_rows();
        }
        changed
    }

    fn fill_guess_feedback(&mut self, ctx: &Context, guess: &str) {
        if guess.len() != self.data.len {
            return;
        }
        if self.feedback_rows.iter().any(|row| row.guess == guess) {
            self.tab = InputTab::GuessFeedback;
            self.notify(
                ctx,
                format!(
                    "{} is already in guess feedback",
                    guess.to_ascii_uppercase()
                ),
            );
            return;
        }
        self.feedback_rows
            .push(FeedbackRow::draft(guess.to_owned(), self.data.len));
        self.recompute_auto_fills();
        self.sync_guesses_from_rows();
        self.tab = InputTab::GuessFeedback;
        self.new_guess.clear();
        self.new_guess_error = None;
        self.bump();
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
            DictionaryChoice::Guesses | DictionaryChoice::Likely => official_guesses(),
            DictionaryChoice::Custom => &self.data.custom_words,
        }
    }

    fn dictionary_subtitle(&self) -> String {
        match self.data.dictionary {
            DictionaryChoice::Answers => "Wordle answers".to_owned(),
            DictionaryChoice::Guesses => "Accepted guesses".to_owned(),
            DictionaryChoice::Likely => "Likely answers".to_owned(),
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
                DictionaryChoice::Answers
                | DictionaryChoice::Guesses
                | DictionaryChoice::Likely => official_guesses()
                    .iter()
                    .filter(|word| word.len() == self.data.len)
                    .cloned()
                    .collect(),
            };
            self.derived_universe_revision = self.universe_revision;
        }

        if self.derived_revision != self.revision {
            self.recompute_auto_fills();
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
            let likely_words = if self.data.dictionary == DictionaryChoice::Answers {
                frequency::likely_words_matching(&self.constraints)
            } else {
                Vec::new()
            };
            let likely_override = likely_answer_override(
                self.data.dictionary,
                self.data.len,
                feedbacks.is_empty(),
                self.data.clues.is_empty(),
                &candidates,
                likely_words,
            );
            let mut candidates = candidates;
            if let Some(likely) = likely_override {
                candidates = likely;
                self.likely_overridden = true;
            } else {
                self.likely_overridden = false;
                if self.data.dictionary == DictionaryChoice::Likely {
                    candidates.sort_by(|left, right| {
                        frequency::prior(right)
                            .total_cmp(&frequency::prior(left))
                            .then_with(|| left.cmp(right))
                    });
                }
            }
            self.likely_candidates = frequency::likely_words(&candidates);
            self.candidates = candidates;
            let constraints = &self.constraints;
            self.candidate_fixed_mask =
                fixed_mask(|position| constraints.fixed_letter(position), self.data.len);
            self.derived_revision = self.revision;
            self.expanded_guess = None;
            self.row_scores = self.compute_row_scores();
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

    fn weighted_ranking(&self) -> bool {
        self.data.dictionary == DictionaryChoice::Likely || self.likely_overridden
    }

    fn start_ranking(&mut self) {
        if self.candidates.len() <= 1 {
            self.rank = RankState::idle();
            return;
        }
        let (cached_scores, cached_complete) = self.cached_next_guess_scores();
        if cached_complete {
            self.rank = RankState {
                job: None,
                blocked: None,
                total_guesses: 0,
                total_pairs: 0,
                lookahead_scores: None,
                cached_scores,
            };
            return;
        }
        let guesses = self.ranking_guess_pool();
        let pairs = guesses.len() as u128 * self.candidates.len() as u128;
        if pairs == 0 {
            self.rank = RankState {
                job: None,
                blocked: None,
                total_guesses: 0,
                total_pairs: 0,
                lookahead_scores: None,
                cached_scores,
            };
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
                lookahead_scores: None,
                cached_scores,
            };
            return;
        }
        let job = if self.weighted_ranking() {
            RankingJob::new_likely(&self.candidates, &guesses, LOOKAHEAD_WINDOW.max(5))
        } else {
            RankingJob::new(&self.candidates, &guesses, LOOKAHEAD_WINDOW.max(5))
        };
        self.rank = RankState {
            job: Some(job),
            blocked: None,
            total_guesses: guesses.len(),
            total_pairs: pairs,
            lookahead_scores: None,
            cached_scores,
        };
    }

    fn advance_ranking(&mut self, ctx: &Context) {
        let Some(job) = self.rank.job.as_mut() else {
            return;
        };
        let done = job.is_done();
        if !done {
            job.step(RANK_PAIRS_PER_FRAME);
        }
        let finished = job.is_done();
        if finished && self.rank.lookahead_scores.is_none() {
            let results = job.results().to_vec();
            let ordered = if self.weighted_ranking() {
                results
            } else {
                order_scores_by_lookahead(&self.candidates, results)
            };
            self.rank.lookahead_scores = Some(ordered.into_iter().take(5).collect());
            ctx.request_repaint();
        } else if !finished {
            ctx.request_repaint();
        }
    }

    /// Luck and skill for each played guess row, scored against the current word list.
    fn compute_row_scores(&self) -> Vec<RowScore> {
        let len = self.data.len;
        let source = self.answer_source();
        let feedbacks: Vec<Option<GuessFeedback>> = self
            .feedback_rows
            .iter()
            .map(FeedbackRow::to_feedback)
            .collect();
        let official_mode = len == 5
            && self.data.dictionary == DictionaryChoice::Answers
            && self.data.clues.is_empty();
        let official_starter = if official_mode {
            feedbacks
                .iter()
                .find_map(|feedback| feedback.as_ref())
                .map(|feedback| feedback.guess.clone())
                .filter(|starter| starters(BookUniverse::Answers).contains(&starter.as_str()))
        } else {
            None
        };
        let mut scores = Vec::with_capacity(self.feedback_rows.len());
        for index in 0..self.feedback_rows.len() {
            let row = &self.feedback_rows[index];
            let Some(feedback) = feedbacks[index].as_ref() else {
                scores.push(RowScore::default());
                continue;
            };
            let history: Vec<GuessFeedback> = feedbacks[..index]
                .iter()
                .filter_map(|earlier| earlier.clone())
                .collect();
            let constraints = Constraints::build(len, &[], &history);
            let candidates: Vec<String> = source
                .iter()
                .filter(|word| constraints.matches(word))
                .cloned()
                .collect();
            let luck = guess_luck(&row.guess, feedback.pattern, &candidates);
            let skill = row_skill(
                &row.guess,
                feedback.pattern,
                &candidates,
                index,
                official_mode,
                official_starter.as_deref(),
                &feedbacks[..index],
            );
            scores.push(RowScore { luck, skill });
        }
        scores
    }

    fn cached_next_guess_scores(&self) -> (Vec<GuessScore>, bool) {
        if self.data.len != 5 || !self.data.clues.is_empty() || self.likely_overridden {
            return (Vec::new(), false);
        }
        let feedbacks = self.data.guesses_for_constraints();
        let (universe, uses_answer_tree) = match self.data.dictionary {
            DictionaryChoice::Answers => (BookUniverse::Answers, true),
            DictionaryChoice::Guesses => (BookUniverse::Accepted, false),
            DictionaryChoice::Likely | DictionaryChoice::Custom => return (Vec::new(), false),
        };
        if feedbacks.is_empty() {
            let pool = self.ranking_guess_pool();
            let in_pool = |word: &str| pool.iter().any(|candidate| candidate == word);
            let mut scores = Vec::new();
            for ranking in starter_rankings() {
                if scores.len() >= 5 {
                    break;
                }
                let Some(starter) = cached_guess(universe, ranking.starter, &[]) else {
                    continue;
                };
                if !in_pool(starter) {
                    continue;
                }
                let Some(mut score) = score_guess(starter, &self.candidates) else {
                    continue;
                };
                if uses_answer_tree {
                    score.expected_guesses = ranking.expected_guesses;
                }
                scores.push(score);
            }
            let complete = scores.len() >= 5;
            return (scores, complete);
        }
        let first = feedbacks.first().expect("feedback list is not empty");
        let starter = first.guess.clone();
        if !starters(universe).contains(&starter.as_str()) {
            return (Vec::new(), false);
        }
        let history: Vec<(&str, Pattern)> = feedbacks
            .iter()
            .map(|feedback| (feedback.guess.as_str(), feedback.pattern))
            .collect();
        let recommendations = cached_recommendations(universe, starter.as_str(), &history, 2);
        if recommendations.is_empty() {
            return (Vec::new(), false);
        }
        let scores: Vec<GuessScore> = recommendations
            .into_iter()
            .filter_map(|guess| score_guess(guess, &self.candidates))
            .collect();
        if scores.is_empty() {
            return (Vec::new(), false);
        }
        (scores, false)
    }

    fn find_ranked_score(&self, guess: &str) -> Option<GuessScore> {
        if let Some(score) = self
            .rank
            .cached_scores
            .iter()
            .find(|score| score.guess == guess)
        {
            return Some(score.clone());
        }
        if let Some(score) = self
            .rank
            .lookahead_scores
            .as_ref()
            .and_then(|scores| scores.iter().find(|score| score.guess == guess))
        {
            return Some(score.clone());
        }
        self.rank
            .job
            .as_ref()?
            .results()
            .iter()
            .find(|score| score.guess == guess)
            .cloned()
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
            DictionaryChoice::Answers | DictionaryChoice::Guesses | DictionaryChoice::Likely
                if self.data.len != 5 =>
            {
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
        self.info_anchor = None;

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.background)
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                let grid_index = ui.painter().add(egui::Shape::Noop);
                ScrollArea::vertical()
                    .id_salt("page-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                        let total_width = ui.available_width();
                        let max_width = 1280.0;
                        let side_pad = if total_width < 420.0 {
                            10.0
                        } else {
                            ((total_width - max_width) / 2.0).max(16.0)
                        };
                        let content_width = (total_width - side_pad * 2.0).max(160.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(side_pad);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.set_width(content_width);
                                ui.add_space(22.0);
                                self.header(ui, &p);
                                ui.add_space(16.0);
                                let width = ui.available_width();
                                let min_left =
                                    320.0 + self.data.len.saturating_sub(5) as f32 * 15.0;
                                if width >= 780.0 {
                                    let gap = 16.0;
                                    let left_width = (width * 0.36)
                                        .clamp(min_left, 430.0)
                                        .min((width - gap - 440.0).max(min_left));
                                    let right_width = (width - left_width - gap).max(240.0);
                                    two_column_layout(
                                        ui,
                                        left_width,
                                        right_width,
                                        gap,
                                        |left, right| {
                                            self.left_panel(left, &p);
                                            self.right_panel(right, &p);
                                        },
                                    );
                                } else {
                                    self.left_panel(ui, &p);
                                    ui.add_space(16.0);
                                    self.right_panel(ui, &p);
                                }
                                ui.add_space(24.0);
                            });
                        });
                    });
                let rect = ui.max_rect();
                ui.painter().set(grid_index, page_grid_shape(rect, &p));
            });

        self.show_info_popup(ctx, &p);
        self.show_help_modal(ctx, &p);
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
        let compact = ui.available_width() < 560.0;
        if compact {
            ui.horizontal(|ui| {
                brand_mark(ui, p);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(
                        RichText::new("Word Lattice")
                            .font(display(25.0))
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new("Clue-first Wordle workbench")
                            .font(regular(12.0))
                            .color(p.muted),
                    );
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| self.header_controls(ui, p));
        } else {
            ui.horizontal(|ui| {
                brand_mark(ui, p);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(
                        RichText::new("Word Lattice")
                            .font(display(25.0))
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new("Clue-first Wordle workbench")
                            .font(regular(12.5))
                            .color(p.muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.header_controls(ui, p);
                });
            });
        }
        ui.add_space(12.0);
        divider(ui, p);
    }

    fn header_controls(&mut self, ui: &mut Ui, p: &Palette) {
        let (theme_icon, theme_tip) = match self.data.theme {
            ThemeMode::Light => (Icon::Sun, "Switch to the dark theme"),
            ThemeMode::Dark => (Icon::Moon, "Switch to the light theme"),
        };
        if icon_button_sized(ui, p, theme_icon, theme_tip, 34.0).clicked() {
            self.data.theme = self.data.theme.toggled();
        }
        if icon_button_sized(ui, p, Icon::Help, "How to use Word Lattice", 34.0).clicked() {
            self.help_open = true;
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
                        .font(display_semibold(21.0))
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

            let derived_clues = self.feedback_clues();
            let clue_count = self.data.clues.len() + derived_clues.len();
            let tab_spacing = 8.0;
            let tab_width = ((ui.available_width() - tab_spacing) / 2.0).max(120.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tab_spacing;
                let clue_tab = self.tab_button(
                    ui,
                    p,
                    &format!("Letter clues  {clue_count}"),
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
                InputTab::LetterClues => self.letter_clue_tab(ui, p, &derived_clues),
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

    fn letter_clue_tab(&mut self, ui: &mut Ui, p: &Palette, derived_clues: &[DerivedClue]) {
        if self.data.clues.is_empty() && derived_clues.is_empty() {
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
                        let spacing = 5.0;
                        let available = ui.available_width();
                        let gaps = spacing * (len as f32 + 2.0);
                        let fixed = 36.0 + 2.0 + 30.0;
                        let cell = ((available - fixed - gaps) / len.max(1) as f32)
                            .clamp(14.0, 36.0)
                            .floor();
                        let badge_size = cell.clamp(26.0, 36.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = spacing;
                            let _ = letter_badge(ui, p, letter, badge_size);
                            ui.add_space(2.0);
                            for position in 0..len {
                                let allowed = clue.is_allowed(position);
                                let response = clue_cell(ui, p, letter, allowed, false, true, cell);
                                if response.clicked() {
                                    clue.set_allowed(position, !allowed);
                                    row_changed = true;
                                }
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(ui, p, Icon::X, "Remove this clue").clicked() {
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

        if !derived_clues.is_empty() {
            let len = self.data.len;
            ui.add_space(2.0);
            ui.label(
                RichText::new("From guess feedback")
                    .font(semibold(12.0))
                    .color(p.muted),
            );
            ui.add_space(4.0);
            for derived in derived_clues {
                let clue = &derived.clue;
                let letter = clue.display_letter();
                Frame::new()
                    .fill(p.surface_alt)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(13)
                    .inner_margin(Margin::symmetric(10, 9))
                    .show(ui, |ui| {
                        let spacing = 5.0;
                        let available = ui.available_width();
                        let gaps = spacing * (len as f32 + 1.0);
                        let fixed = 36.0 + 2.0;
                        let cell = ((available - fixed - gaps) / len.max(1) as f32)
                            .clamp(14.0, 36.0)
                            .floor();
                        let badge_size = cell.clamp(26.0, 36.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = spacing;
                            let _ = letter_badge(ui, p, letter, badge_size);
                            ui.add_space(2.0);
                            for position in 0..len {
                                let allowed = clue.is_allowed(position);
                                let is_fixed = derived.fixed & (1 << position) != 0;
                                let _ = clue_cell(ui, p, letter, allowed, is_fixed, false, cell);
                            }
                        });
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(clue.presence.label())
                                .font(medium(12.0))
                                .color(p.text),
                        );
                    });
                ui.add_space(6.0);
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
        let len = self.data.len;
        let mut submit = false;
        ui.horizontal(|ui| {
            let button_width = 74.0;
            let field_width = (ui.available_width() - button_width - 8.0).max(80.0);
            let response = ui.add(
                TextEdit::singleline(&mut self.new_guess)
                    .hint_text(RichText::new(format!("{len}-letter guess")).color(p.faint))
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
                self.recompute_auto_fills();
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
        let scores = self.row_scores.clone();
        let spacing = 4.0;
        let row_inner = (ui.available_width() - 20.0).max(120.0);
        let max_meters = scores
            .iter()
            .map(|score| score.luck.is_some() as usize + score.skill.is_some() as usize)
            .max()
            .unwrap_or(0);
        let meter_reserve = max_meters as f32 * (34.0 + spacing);
        let fixed = 18.0 + 30.0 + spacing * 4.0 + meter_reserve;
        let gaps = spacing * len.saturating_sub(1) as f32;
        let tile_size = ((row_inner - fixed - gaps) / len as f32)
            .clamp(16.0, 44.0)
            .floor();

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
                        ui.spacing_mut().item_spacing.x = spacing;
                        ui.label(
                            RichText::new(format!("{:02}", index + 1))
                                .font(mono(11.0))
                                .color(p.faint),
                        );
                        for (position, character) in row.guess.chars().enumerate() {
                            let state = row.cells.get(position).copied().unwrap_or(Cell::Gray);
                            let response = feedback_tile(ui, p, character, state, tile_size);
                            if response.clicked() {
                                row.cells[position] = FeedbackRow::cycle_cell(state);
                                if let Some(auto) = row.auto.get_mut(position) {
                                    *auto = false;
                                }
                                row_changed = true;
                            }
                            let mut context_choice: Option<Cell> = None;
                            response.context_menu(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.horizontal(|ui| {
                                    for color in [Cell::Gray, Cell::Yellow, Cell::Green] {
                                        let selected = state == color;
                                        let frame = Frame::new()
                                            .stroke(if selected {
                                                Stroke::new(2.0_f32, p.accent)
                                            } else {
                                                Stroke::NONE
                                            })
                                            .corner_radius(10)
                                            .inner_margin(Margin::same(2));
                                        let tile = frame
                                            .show(ui, |ui| {
                                                feedback_tile(ui, p, character, color, 30.0)
                                            })
                                            .inner;
                                        if tile.clicked() {
                                            context_choice = Some(color);
                                            ui.close_menu();
                                        }
                                    }
                                });
                            });
                            if let Some(color) = context_choice {
                                if row.cells[position] != color {
                                    row.cells[position] = color;
                                    if let Some(auto) = row.auto.get_mut(position) {
                                        *auto = false;
                                    }
                                    row_changed = true;
                                }
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, Icon::X, "Remove this guess").clicked() {
                                remove_index = Some(index);
                            }
                            if let Some(score) = scores.get(index).copied() {
                                if let Some(luck) = score.luck {
                                    luck_bar(ui, p, luck, tile_size);
                                }
                                if let Some(skill) = score.skill {
                                    skill_bar(ui, p, skill, tile_size);
                                }
                            }
                        });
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
            ui.add_space(12.0);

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
                return;
            }

            // Ranked next guesses always lead the panel; the word list follows below.
            self.ranked_guesses_view(ui, p);
            ui.add_space(14.0);
            divider(ui, p);
            ui.add_space(10.0);
            ui.label(
                RichText::new(format!(
                    "All {} matching words",
                    count(self.candidates.len())
                ))
                .font(semibold(13.0))
                .color(p.text),
            );
            if self.data.dictionary != DictionaryChoice::Likely
                && !self.likely_candidates.is_empty()
            {
                ui.label(
                    RichText::new("Tinted words are likely answers.")
                        .font(regular(11.5))
                        .color(p.muted),
                );
            }
            ui.add_space(4.0);
            self.candidate_list_view(ui, p);
        });
    }

    fn possibilities_header(&mut self, ui: &mut Ui, p: &Palette) {
        let mut choice = self.data.dictionary;
        let mut open_custom = false;
        if ui.available_width() < 300.0 {
            ui.label(
                RichText::new("Possibilities")
                    .font(display_semibold(21.0))
                    .color(p.text),
            );
            ui.add_space(4.0);
            let width = ui.available_width().clamp(140.0, 220.0);
            ui.horizontal(|ui| {
                self.dictionary_combo(ui, p, &mut choice, &mut open_custom, width);
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Possibilities")
                        .font(display_semibold(21.0))
                        .color(p.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let width = 178.0_f32.min(ui.available_width()).max(120.0);
                    self.dictionary_combo(ui, p, &mut choice, &mut open_custom, width);
                });
            });
        }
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
        ui.add_space(2.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            let count_text = count(self.candidates.len());
            ui.label(RichText::new(count_text).font(mono_bold(36.0)).color(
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
                    match self.data.dictionary {
                        DictionaryChoice::Answers => "possible answers",
                        DictionaryChoice::Likely => "accepted guesses, ordered by frequency",
                        _ => "words searched",
                    }
                ))
                .font(regular(12.5))
                .color(p.muted),
            );
            if self.data.dictionary != DictionaryChoice::Likely
                && !self.likely_candidates.is_empty()
            {
                ui.label(
                    RichText::new(format!("· {} likely", count(self.likely_candidates.len())))
                        .font(medium(12.5))
                        .color(p.accent),
                )
                .on_hover_text("Common words treated as more likely answers.");
            }
        });
    }

    fn dictionary_combo(
        &self,
        ui: &mut Ui,
        p: &Palette,
        choice: &mut DictionaryChoice,
        open_custom: &mut bool,
        width: f32,
    ) {
        let selected = format!(
            "{} · {}",
            self.dictionary_subtitle(),
            count(self.answer_source().len())
        );
        ui.scope(|ui| {
            ComboBox::from_id_salt("dictionary-choice")
                .selected_text(RichText::new(selected).font(medium(12.0)).color(p.text))
                .width(width)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        choice,
                        DictionaryChoice::Answers,
                        format!("Wordle answers · {}", count(official_answers().len())),
                    );
                    ui.selectable_value(
                        choice,
                        DictionaryChoice::Guesses,
                        format!("Accepted guesses · {}", count(official_guesses().len())),
                    );
                    ui.selectable_value(
                        choice,
                        DictionaryChoice::Likely,
                        format!("Likely answers · {}", count(official_guesses().len())),
                    )
                    .on_hover_text(
                        "Accepted guesses, sorted and ranked by English word frequency. Common words are treated as more likely answers.",
                    );
                    if !self.data.custom_words.is_empty() {
                        ui.selectable_value(
                            choice,
                            DictionaryChoice::Custom,
                            format!("Custom list · {}", count(self.data.custom_words.len())),
                        );
                    }
                    ui.separator();
                    if ui
                        .selectable_label(false, "Load custom word list…")
                        .clicked()
                    {
                        *open_custom = true;
                    }
                });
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
        let mut add_guess = false;
        let mut copy = false;
        let len = self.data.len.max(1) as f32;
        lattice_panel(ui, p, |ui| {
            ui.horizontal(|ui| {
                hero_rank_badge(ui, p, "1");
                ui.label(
                    RichText::new("Only one word fits every clue")
                        .font(semibold(12.0))
                        .color(p.signal),
                );
            });
            ui.add_space(8.0);
            let gap = if ui.available_width() < 300.0 {
                4.0
            } else {
                6.0
            };
            let cell = ((ui.available_width() - (len - 1.0) * gap) / len)
                .clamp(30.0, 52.0)
                .floor();
            let response = lattice_tiles(ui, p, &word, cell, gap, true);
            if response.clicked() {
                copy = true;
            }
            response.on_hover_text("Click to copy the answer");
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                if panel_button(ui, p, "Use this answer", true)
                    .on_hover_text("Add to guess feedback")
                    .clicked()
                {
                    add_guess = true;
                }
                ui.label(
                    RichText::new("Click the tiles to copy the word.")
                        .font(regular(12.0))
                        .color(p.on_panel_muted),
                );
            });
        });
        if add_guess {
            let ctx = ui.ctx().clone();
            self.fill_guess_feedback(&ctx, &word);
        } else if copy {
            ui.ctx().copy_text(word.to_ascii_uppercase());
            let ctx = ui.ctx().clone();
            self.notify(&ctx, format!("Copied {}", word.to_ascii_uppercase()));
        }
    }

    fn candidate_list_view(&mut self, ui: &mut Ui, p: &Palette) {
        let total = self.candidates.len();
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 40.0).max(80.0);
            let response = ui.add(
                TextEdit::singleline(&mut self.candidates_filter)
                    .hint_text(RichText::new("Filter words, e.g. _r___").color(p.faint))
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
            let clear = icon_button(ui, p, Icon::X, "Clear the word filter");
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

        let len = self.data.len.max(1);
        let fill_size = 24.0;
        let fill_gap = 4.0;
        let inner_width = (ui.available_width() - 14.0).max(120.0);
        let gaps = 4.0 * len.saturating_sub(1) as f32;
        let max_cell = if len <= 5 { 24.0 } else { 21.0 };
        let min_cell = if len > 8 { 4.0 } else { 10.0 };
        let cell = ((inner_width - fill_size - fill_gap - gaps) / len as f32)
            .clamp(min_cell, max_cell)
            .floor();
        let word_width = len as f32 * cell + gaps;
        let item_width = word_width + fill_gap + fill_size;
        let column_gap = 24.0;
        let columns = if inner_width >= 360.0 && inner_width >= item_width * 2.0 + column_gap {
            2
        } else {
            1
        };
        let row_height = cell + 20.0;
        let row_count = filtered.len().div_ceil(columns);
        let max_height = if row_count <= 7 {
            row_count as f32 * row_height + 2.0
        } else {
            7.5 * row_height
        };
        let column_width = ((inner_width - column_gap * columns.saturating_sub(1) as f32)
            / columns as f32)
            .max(item_width);
        let fixed = self.candidate_fixed_mask;
        let mut copy_word: Option<String> = None;
        let mut fill_guess: Option<String> = None;

        ScrollArea::vertical()
            .id_salt("candidate-scroll")
            .max_height(max_height)
            .min_scrolled_height(max_height)
            .auto_shrink([false, false])
            .show_rows(ui, row_height, row_count, |ui, range| {
                ui.spacing_mut().item_spacing = Vec2::new(column_gap, 0.0);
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
                                    ui.spacing_mut().item_spacing.x = fill_gap;
                                    let likely_word = self.data.dictionary
                                        != DictionaryChoice::Likely
                                        && self
                                            .likely_candidates
                                            .iter()
                                            .any(|candidate| candidate == *word);
                                    let response =
                                        mini_tiles(ui, p, word, cell, 4.0, fixed, likely_word);
                                    if response.clicked() {
                                        copy_word = Some((*word).clone());
                                    }
                                    let response =
                                        if self.data.dictionary == DictionaryChoice::Likely {
                                            let hint = match frequency::rank(word) {
                                                Some(rank) => format!(
                                                    "Common word rank {} of {} · Click to copy",
                                                    count(rank),
                                                    count(frequency::ranked_word_count())
                                                ),
                                                None => "No corpus frequency entry · Click to copy"
                                                    .to_owned(),
                                            };
                                            response.on_hover_text(hint)
                                        } else if likely_word {
                                            response.on_hover_text(
                                                "Likely answer (common word) · Click to copy",
                                            )
                                        } else {
                                            response.on_hover_text("Click to copy")
                                        };
                                    let _ = response;
                                    if icon_button_sized(
                                        ui,
                                        p,
                                        Icon::ArrowDownToLine,
                                        "Add to guess feedback",
                                        fill_size,
                                    )
                                    .clicked()
                                    {
                                        fill_guess = Some((*word).clone());
                                    }
                                },
                            );
                        }
                    });
                }
            });

        if let Some(word) = fill_guess {
            let ctx = ui.ctx().clone();
            self.fill_guess_feedback(&ctx, &word);
        } else if let Some(word) = copy_word {
            let ctx = ui.ctx().clone();
            ctx.copy_text(word.to_ascii_uppercase());
            self.notify(&ctx, format!("Copied {}", word.to_ascii_uppercase()));
        }
    }

    fn ranked_guesses_view(&mut self, ui: &mut Ui, p: &Palette) {
        if self.candidates.len() <= 1 {
            return;
        }
        let pool_label = if self.data.remaining_only {
            "Remaining words"
        } else {
            "Any accepted guess"
        };

        let blocked = self.rank.blocked.clone();
        let live_scores: Vec<GuessScore> = if let Some(job) = self.rank.job.as_ref() {
            self.rank
                .lookahead_scores
                .clone()
                .unwrap_or_else(|| job.results().iter().take(5).cloned().collect())
        } else {
            Vec::new()
        };
        let mut scores = self.rank.cached_scores.clone();
        for score in live_scores {
            if scores.len() >= 5 {
                break;
            }
            if !scores.iter().any(|existing| existing.guess == score.guess) {
                scores.push(score);
            }
        }
        scores.truncate(5);
        let progress = self.rank.job.as_ref().map(|job| {
            let total = job.total_guesses();
            let fraction = if total == 0 {
                1.0
            } else {
                job.processed_guesses() as f32 / total as f32
            };
            (total, fraction, job.is_done())
        });
        let mut expanded = self.expanded_guess.clone();
        let mut newly_clicked: Option<String> = None;
        let mut fill_guess: Option<String> = None;
        let mut toggle_info: Option<(String, Rect)> = None;
        let mut clear_info = false;
        let mut anchor_update: Option<Rect> = None;
        let mut toggle_pool = false;
        let strategy_candidates = self.candidates.clone();
        let strategy_likely = self.likely_candidates.clone();

        lattice_panel(ui, p, |ui| {
            if ui.available_width() < 300.0 {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Next guesses")
                            .font(display_semibold(20.0))
                            .color(p.on_panel),
                    );
                    if panel_button(ui, p, pool_label, false)
                        .on_hover_text(
                            "Switch the guess pool: every accepted guess, or only words still possible",
                        )
                        .clicked()
                    {
                        toggle_pool = true;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Next guesses")
                            .font(display_semibold(20.0))
                            .color(p.on_panel),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if panel_button(ui, p, pool_label, false)
                            .on_hover_text(
                                "Switch the guess pool: every accepted guess, or only words still possible",
                            )
                            .clicked()
                        {
                            toggle_pool = true;
                        }
                    });
                });
            }

            ui.add_space(8.0);

            if let Some(message) = blocked.clone() {
                Frame::new()
                    .fill(p.panel_row)
                    .stroke(Stroke::new(1.0_f32, p.panel_border))
                    .corner_radius(12)
                    .inner_margin(Margin::same(13))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Ranking is paused for this size")
                                .font(display_semibold(14.0))
                                .color(p.on_panel),
                        );
                        ui.label(
                            RichText::new(message)
                                .font(regular(12.5))
                                .color(p.on_panel_muted),
                        );
                        if !self.data.remaining_only {
                            let alternative =
                                self.candidates.len() as u128 * self.candidates.len() as u128;
                            let every_guess_fits = self.universe.len() as u128
                                * self.candidates.len() as u128
                                <= MAX_RANK_PAIRS;
                            if alternative <= MAX_RANK_PAIRS
                                && !every_guess_fits
                                && panel_button(ui, p, "Rank remaining words only", true).clicked()
                            {
                                toggle_pool = true;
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
                            .color(p.on_panel_faint),
                        );
                    });
            }

            if !scores.is_empty() {
                if let Some((total_guesses, fraction, done)) = progress {
                    if !done {
                        ui.label(
                            RichText::new(format!(
                                "Ranking {} guesses against {} words… {}%",
                                count(total_guesses),
                                count(self.candidates.len()),
                                (fraction * 100.0).round() as u32
                            ))
                            .font(regular(12.0))
                            .color(p.on_panel_muted),
                        );
                        panel_progress_bar(ui, p, fraction);
                        ui.add_space(4.0);
                    }
                }
            }

            let len = self.data.len.max(1) as f32;
            for (rank, score) in scores.iter().enumerate() {
                let is_open = expanded.as_deref() == Some(score.guess.as_str());
                let is_info = self.info_open.as_deref() == Some(score.guess.as_str());
                if rank == 0 {
                    ui.horizontal(|ui| {
                        hero_rank_badge(ui, p, "1");
                        ui.label(
                            RichText::new("Best next guess")
                                .font(semibold(12.0))
                                .color(p.signal),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let info = panel_icon_button(ui, p, Icon::Info, "", 30.0, true);
                            let strategy = classify_guess_strategy(
                                &score.guess,
                                &strategy_candidates,
                                &strategy_likely,
                            );
                            let info = if is_info {
                                info
                            } else {
                                info.on_hover_ui(|ui| {
                                    guess_info_ui(
                                        ui,
                                        p,
                                        score,
                                        strategy,
                                        strategy_likely.len(),
                                        strategy_candidates.len(),
                                    )
                                })
                            };
                            if is_info {
                                anchor_update = Some(info.rect);
                            }
                            if info.clicked() {
                                if is_info {
                                    clear_info = true;
                                } else {
                                    toggle_info = Some((score.guess.clone(), info.rect));
                                }
                            }
                        });
                    });
                    ui.add_space(8.0);
                    let tile_gap = 5.0;
                    let cell = ((ui.available_width() - (len - 1.0) * tile_gap) / len)
                        .clamp(28.0, 46.0)
                        .floor();
                    let tiles = lattice_tiles(ui, p, &score.guess, cell, tile_gap, true);
                    if tiles.clicked() {
                        newly_clicked = Some(score.guess.clone());
                    }
                    tiles.on_hover_text("Click for the feedback breakdown");
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        if panel_button(ui, p, "Use this guess", true)
                            .on_hover_text("Fill this guess into Guess feedback")
                            .clicked()
                        {
                            fill_guess = Some(score.guess.clone());
                        }
                        ui.label(
                            RichText::new(format!("{:.2} bits", score.entropy_bits))
                                .font(mono(11.5))
                                .color(p.on_panel),
                        );
                        ui.label(
                            RichText::new("·")
                                .font(regular(11.5))
                                .color(p.on_panel_faint),
                        );
                        ui.label(
                            RichText::new(format!("worst case {}", score.worst_case))
                                .font(mono(11.5))
                                .color(p.on_panel_muted),
                        );
                        ui.label(
                            RichText::new("·")
                                .font(regular(11.5))
                                .color(p.on_panel_faint),
                        );
                        ui.label(
                            RichText::new(format!("{:.2} expected", score.expected_remaining))
                                .font(mono(11.5))
                                .color(p.on_panel_muted),
                        );
                    });
                    if is_open {
                        ui.add_space(8.0);
                        self.guess_breakdown_ui(ui, p, score);
                    }
                    if rank + 1 < scores.len() {
                        ui.add_space(10.0);
                        divider_on_ink(ui, p);
                        ui.add_space(10.0);
                    }
                } else {
                    let fill = if is_open { p.panel_border } else { p.panel_row };
                    let stroke = if is_open || is_info {
                        p.signal
                    } else {
                        p.panel_border
                    };
                    Frame::new()
                        .fill(fill)
                        .stroke(Stroke::new(1.0_f32, stroke))
                        .corner_radius(12)
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            let narrow_row = ui.available_width() < 280.0;
                            let tile_gap = if narrow_row { 3.0 } else { 4.0 };
                            let icon_size = if narrow_row { 26.0 } else { 28.0 };
                            let reserve = 64.0 + icon_size + 18.0;
                            let cell = ((ui.available_width() - reserve - (len - 1.0) * tile_gap)
                                / len)
                                .clamp(12.0, 26.0)
                                .floor();
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(
                                    RichText::new(format!("{}", rank + 1))
                                        .font(mono_bold(14.0))
                                        .color(p.on_panel_faint),
                                );
                                let tiles =
                                    panel_mini_tiles(ui, p, &score.guess, cell, tile_gap, true);
                                if tiles.clicked() {
                                    newly_clicked = Some(score.guess.clone());
                                }
                                tiles.on_hover_text("Click for the feedback breakdown");
                                if panel_button(ui, p, "Use", false)
                                    .on_hover_text("Fill into guess feedback")
                                    .clicked()
                                {
                                    fill_guess = Some(score.guess.clone());
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let info =
                                        panel_icon_button(ui, p, Icon::Info, "", icon_size, false);
                                    let strategy = classify_guess_strategy(
                                        &score.guess,
                                        &strategy_candidates,
                                        &strategy_likely,
                                    );
                                    let info = if is_info {
                                        info
                                    } else {
                                        info.on_hover_ui(|ui| {
                                            guess_info_ui(
                                                ui,
                                                p,
                                                score,
                                                strategy,
                                                strategy_likely.len(),
                                                strategy_candidates.len(),
                                            )
                                        })
                                    };
                                    if is_info {
                                        anchor_update = Some(info.rect);
                                    }
                                    if info.clicked() {
                                        if is_info {
                                            clear_info = true;
                                        } else {
                                            toggle_info = Some((score.guess.clone(), info.rect));
                                        }
                                    }
                                });
                            });
                            if is_open {
                                ui.add_space(8.0);
                                self.guess_breakdown_ui(ui, p, score);
                            }
                        });
                    ui.add_space(6.0);
                }
            }

            if !scores.is_empty() {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "Click a guess to see feedback groups and expected guesses. Hover the info icon for details.",
                    )
                    .font(regular(11.5))
                    .color(p.on_panel_muted),
                );
            }
        });

        if toggle_pool {
            self.toggle_remaining_only();
        }
        if clear_info {
            self.info_open = None;
            self.info_anchor = None;
        }
        if let Some((guess, rect)) = toggle_info {
            self.info_open = Some(guess);
            self.info_anchor = Some(rect);
        }
        if let Some(rect) = anchor_update {
            self.info_anchor = Some(rect);
        }
        if let Some(clicked) = newly_clicked {
            if expanded.as_deref() == Some(clicked.as_str()) {
                expanded = None;
            } else {
                expanded = Some(clicked);
            }
        }
        self.expanded_guess = expanded;
        if let Some(guess) = fill_guess {
            let ctx = ui.ctx().clone();
            self.fill_guess_feedback(&ctx, &guess);
        }
    }

    /// The expanded feedback breakdown for one ranked guess, drawn as a paper card on the ink panel.
    fn guess_breakdown_ui(&self, ui: &mut Ui, p: &Palette, score: &GuessScore) {
        Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(12)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Splits {} words into {} feedback groups. Largest:",
                        count(self.candidates.len()),
                        score.buckets.len()
                    ))
                    .font(regular(11.5))
                    .color(p.muted),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    ui.label(
                        RichText::new(format!(
                            "Expected {:.2} guesses total",
                            score.expected_guesses
                        ))
                        .font(semibold(11.5))
                        .color(p.text),
                    );
                    expected_guesses_bar(ui, p, score.expected_guesses, 6.0, 72.0, 5.0);
                });
                ui.add_space(4.0);
                let mut groups = score.buckets.clone();
                groups
                    .sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
                let shown_groups: Vec<(Pattern, usize)> = groups.iter().take(8).copied().collect();
                let gap = 8.0;
                let available = ui.available_width().max(1.0);
                let min_group = 138.0;
                let columns =
                    (((available + gap) / (min_group + gap)).floor() as usize).clamp(1, 4);
                let group_width = ((available - gap * (columns as f32 - 1.0)) / columns as f32)
                    .clamp(80.0, available);
                let pattern_len = score.guess.chars().count().max(1) as f32;
                let min_cell = if pattern_len > 8.0 { 4.0 } else { 8.0 };
                for row in shown_groups.chunks(columns) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (pattern, count) in row {
                            let future = expected_guesses_after_group(*pattern, *count);
                            ui.allocate_ui_with_layout(
                                Vec2::new(group_width, 70.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(group_width);
                                    Frame::new()
                                        .fill(p.surface_alt)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(9)
                                        .inner_margin(Margin::symmetric(7, 6))
                                        .show(ui, |ui| {
                                            let inner = (group_width - 14.0).max(24.0);
                                            ui.set_width(inner);
                                            let cell = ((inner - 32.0 - 2.0 * (pattern_len - 1.0))
                                                / pattern_len)
                                                .clamp(min_cell, 18.0)
                                                .floor();
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                pattern_row(ui, p, &score.guess, *pattern, cell);
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format!("×{count}"))
                                                                .font(mono(10.5))
                                                                .color(p.muted),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(4.0);
                                            expected_guesses_bar(
                                                ui,
                                                p,
                                                future,
                                                6.0,
                                                ui.available_width().max(20.0),
                                                5.0,
                                            )
                                            .on_hover_text(format!(
                                                "{:.2} more expected guesses for this group",
                                                future
                                            ));
                                            ui.add_space(2.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!("≈{future:.1} more"))
                                                        .font(regular(10.5))
                                                        .color(p.muted),
                                                )
                                                .wrap(),
                                            );
                                        });
                                },
                            );
                        }
                    });
                    ui.add_space(4.0);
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
}

#[derive(Copy, Clone, Debug, Default)]
struct RowScore {
    luck: Option<u8>,
    skill: Option<u8>,
}

/// Skill of a played guess when it differs from the best guess for that state.
fn row_skill(
    guess: &str,
    pattern: Pattern,
    candidates: &[String],
    index: usize,
    official_mode: bool,
    official_starter: Option<&str>,
    earlier: &[Option<GuessFeedback>],
) -> Option<u8> {
    if candidates.is_empty() {
        return None;
    }
    let known_best: Option<String> = if index == 0 && official_mode {
        starter_rankings()
            .first()
            .map(|ranking| ranking.starter.to_owned())
    } else if official_mode {
        let starter = official_starter?;
        let before: Vec<(&str, Pattern)> = earlier
            .iter()
            .filter_map(|feedback| feedback.as_ref())
            .map(|feedback| (feedback.guess.as_str(), feedback.pattern))
            .collect();
        cached_guess(BookUniverse::Answers, starter, &before).map(str::to_owned)
    } else {
        None
    };
    let best_guess = match known_best {
        Some(best) => best,
        None if candidates.len() <= 400 => rank_guesses(candidates, candidates, 1)
            .into_iter()
            .next()
            .map(|score| score.guess)?,
        None => return None,
    };
    if guess == best_guess {
        return None;
    }
    score_guess_skill(guess, pattern, candidates, &best_guess)
}

/// Luck of a played guess: 50 is the expected amount of information, above 50 is luckier.
fn guess_luck(guess: &str, pattern: Pattern, candidates: &[String]) -> Option<u8> {
    let played = score_guess(guess, candidates)?;
    let remaining = played
        .buckets
        .iter()
        .find(|(bucket_pattern, _)| *bucket_pattern == pattern)
        .map(|(_, count)| *count)?;
    if remaining == 0 {
        return None;
    }
    let n = candidates.len() as f64;
    let info_for_count = |count: usize| (n / count as f64).log2();
    let actual = info_for_count(remaining);
    let expected = played.entropy_bits;
    let min_info = played
        .buckets
        .iter()
        .map(|(_, count)| info_for_count(*count))
        .fold(f64::INFINITY, f64::min);
    let max_info = played
        .buckets
        .iter()
        .map(|(_, count)| info_for_count(*count))
        .fold(f64::NEG_INFINITY, f64::max);
    let luck = if played.buckets.len() <= 1 || max_info - min_info <= 1e-12 {
        50.0
    } else if actual >= expected {
        let span = (max_info - expected).max(1e-12);
        50.0 + 49.0 * ((actual - expected) / span).clamp(0.0, 1.0)
    } else {
        let span = (expected - min_info).max(1e-12);
        50.0 - 50.0 * ((expected - actual) / span).clamp(0.0, 1.0)
    };
    Some(luck.round().clamp(0.0, 99.0) as u8)
}

fn hero_rank_badge(ui: &mut Ui, p: &Palette, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(9), p.accent);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label.to_owned(),
        mono_bold(15.0),
        p.on_accent,
    );
    response
}

fn divider_on_ink(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, p.panel_border);
}

// ---------------------------------------------------------------------------
// Modals and toast
// ---------------------------------------------------------------------------

impl WordApp {
    fn show_info_popup(&mut self, ctx: &Context, p: &Palette) {
        let Some(guess) = self.info_open.clone() else {
            return;
        };
        let Some(anchor) = self.info_anchor else {
            self.info_open = None;
            return;
        };
        let Some(score) = self.find_ranked_score(&guess) else {
            self.info_open = None;
            return;
        };
        let strategy = classify_guess_strategy(&guess, &self.candidates, &self.likely_candidates);
        let likely_remaining = self.likely_candidates.len();
        let total_remaining = self.candidates.len();
        if ctx.input(|input| input.key_pressed(Key::Escape)) {
            self.info_open = None;
            return;
        }
        let screen = ctx.screen_rect();
        let content_width = (screen.width() - 40.0).clamp(180.0, 240.0);
        let popup_width = content_width + 24.0;
        let max_x = (screen.right() - popup_width - 8.0).max(screen.left() + 8.0);
        let x = (anchor.right() - popup_width).clamp(screen.left() + 8.0, max_x);
        let estimated_height = 188.0;
        let below = anchor.bottom() + 6.0;
        let above = anchor.top() - 6.0 - estimated_height;
        let y = if below + estimated_height > screen.bottom() - 8.0 && above > screen.top() + 8.0 {
            above
        } else {
            below
        };
        let area = egui::Area::new(egui::Id::new(("guess-info-popup", guess)))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(x, y))
            .interactable(true)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(12)
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(content_width);
                        guess_info_ui(ui, p, &score, strategy, likely_remaining, total_remaining);
                    });
            });
        let popup_rect = area.response.rect;
        let clicked_outside = ctx.input(|input| {
            input
                .pointer
                .any_click()
                .then(|| input.pointer.interact_pos())
                .flatten()
                .is_some_and(|position| {
                    !popup_rect.contains(position) && !anchor.contains(position)
                })
        });
        if clicked_outside {
            self.info_open = None;
        }
    }

    fn show_help_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.help_open {
            return;
        }
        let mut open = self.help_open;
        let mut close = false;
        let steps: [(&str, &str); 4] = [
            (
                "Add clues",
                "In Letter clues, pick a letter and click the cells where it can go. Or paste masks such as _R___.",
            ),
            (
                "Add a guess",
                "In Guess feedback, type a guess and press Add. Click its tiles to cycle grey → yellow → green. Right-click a tile to pick a colour.",
            ),
            (
                "Read the possibilities",
                "The right side lists every word that still fits your clues. Click a word to copy it.",
            ),
            (
                "Pick the next guess",
                "Next guesses ranks the best words to play. Click a word for its feedback breakdown. Use the arrow to fill it into Guess feedback.",
            ),
        ];
        egui::Window::new("How to use Word Lattice")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                for (index, (title, body)) in steps.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{}", index + 1))
                                .font(mono(12.0))
                                .color(p.accent),
                        );
                        ui.vertical(|ui| {
                            ui.label(RichText::new(*title).font(semibold(14.0)).color(p.text));
                            ui.label(RichText::new(*body).font(regular(12.5)).color(p.muted));
                        });
                    });
                    ui.add_space(8.0);
                }
                ui.horizontal(|ui| {
                    if button(ui, p, ButtonKind::Primary, "Got it", true).clicked() {
                        close = true;
                    }
                });
            });
        self.help_open = open && !close;
    }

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
                        .hint_text(
                            RichText::new("_R___\nO_OOO\nM__MM\nV_V_V").color(p.faint),
                        )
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
                        .hint_text(RichText::new("Paste code or link here").color(p.faint))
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
                        .hint_text(RichText::new("apple\ncrane\nvroom\n…").color(p.faint))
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
        mono_bold(size * 0.46),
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

/// Deduce a tile colour from the current constraints, if the clues decide it.
fn deduced_cell(
    constraints: &Constraints,
    len: usize,
    position: usize,
    letter: u8,
) -> Option<Cell> {
    let letter = letter.to_ascii_lowercase();
    let rule = constraints.rule(letter)?;
    let allowed = rule.allowed & full_mask(len);
    if constraints.fixed_letter(position) == Some(letter) {
        return Some(Cell::Green);
    }
    if rule.min > 0 {
        let allowed_count = allowed.count_ones() as u8;
        if allowed_count > 0 && rule.min >= allowed_count && allowed & (1 << position) != 0 {
            return Some(Cell::Green);
        }
        return Some(Cell::Yellow);
    }
    if rule.max == 0 {
        return Some(Cell::Gray);
    }
    None
}

fn derive_feedback_clues(len: usize, feedbacks: &[GuessFeedback]) -> Vec<DerivedClue> {
    if len == 0 || feedbacks.is_empty() {
        return Vec::new();
    }
    let constraints = Constraints::build(len, &[], feedbacks);
    let mask = full_mask(len);
    let mut seen = [false; 26];
    for feedback in feedbacks {
        for &byte in feedback.guess.as_bytes() {
            if byte.is_ascii_lowercase() {
                seen[(byte - b'a') as usize] = true;
            }
        }
    }
    let mut derived = Vec::new();
    for (index, present) in seen.iter().enumerate() {
        if !present {
            continue;
        }
        let letter = b'a' + index as u8;
        let Some(rule) = constraints.rule(letter) else {
            continue;
        };
        let mut fixed_positions = 0u32;
        let mut other_fixed = 0u32;
        for position in 0..len {
            match constraints.fixed_letter(position) {
                Some(fixed) if fixed == letter => fixed_positions |= 1 << position,
                Some(_) => other_fixed |= 1 << position,
                None => {}
            }
        }
        let mut allowed = rule.allowed & mask & !other_fixed;
        let fixed_count = fixed_positions.count_ones() as u8;
        if fixed_count > 0 && rule.max <= fixed_count {
            allowed &= fixed_positions;
        }
        let presence = if rule.max == 0 {
            allowed = 0;
            Presence::Absent
        } else if rule.min >= 1 && rule.max == 1 {
            Presence::ExactlyOnce
        } else if rule.min >= 1 {
            Presence::Required
        } else {
            if allowed == mask && rule.max >= len as u8 {
                continue;
            }
            Presence::Optional
        };
        derived.push(DerivedClue {
            clue: LetterClue {
                letter,
                allowed,
                presence,
            },
            fixed: fixed_positions,
        });
    }
    derived
}

fn guess_info_ui(
    ui: &mut Ui,
    p: &Palette,
    score: &GuessScore,
    strategy: GuessStrategy,
    likely_remaining: usize,
    total_remaining: usize,
) {
    ui.set_max_width(240.0);
    strategy_chip(ui, p, strategy.label());
    ui.add_space(3.0);
    ui.label(
        RichText::new(strategy.description())
            .font(regular(11.5))
            .color(p.muted),
    );
    if likely_remaining > 0 {
        ui.label(
            RichText::new(format!(
                "{} of {} remaining words are likely.",
                count(likely_remaining),
                count(total_remaining)
            ))
            .font(regular(11.5))
            .color(p.muted),
        );
    }
    ui.add_space(5.0);
    ui.label(
        RichText::new(format!("{:.2} bits", score.entropy_bits))
            .font(semibold(12.5))
            .color(p.text),
    );
    ui.label(
        RichText::new(format!("Worst case: {} words left", score.worst_case))
            .font(regular(12.0))
            .color(p.muted),
    );
    ui.label(
        RichText::new(format!(
            "Expected: {:.1} words left",
            score.expected_remaining
        ))
        .font(regular(12.0))
        .color(p.muted),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(format!("Expected guesses: {:.2}", score.expected_guesses))
            .font(semibold(12.5))
            .color(p.text),
    );
    expected_guesses_bar(
        ui,
        p,
        score.expected_guesses,
        6.0,
        ui.available_width().clamp(120.0, 216.0),
        6.0,
    );
    ui.label(
        RichText::new("Estimated total guesses from here, including this guess.")
            .font(regular(11.0))
            .color(p.muted),
    );
    ui.add_space(3.0);
    ui.label(
        RichText::new("Higher bits mean the guess splits the remaining words more evenly.")
            .font(regular(11.5))
            .color(p.faint),
    );
}

fn two_column_layout(
    ui: &mut Ui,
    left_width: f32,
    right_width: f32,
    gap: f32,
    add: impl FnOnce(&mut Ui, &mut Ui),
) {
    let top_left = ui.cursor().min;
    let height = (ui.max_rect().bottom() - top_left.y).max(0.0);
    let left_rect = Rect::from_min_size(top_left, Vec2::new(left_width, height));
    let right_rect = Rect::from_min_size(
        top_left + Vec2::new(left_width + gap, 0.0),
        Vec2::new(right_width, height),
    );
    let mut left = ui.new_child(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::top_down_justified(Align::Min)),
    );
    left.set_width(left_width);
    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(right_rect)
            .layout(Layout::top_down_justified(Align::Min)),
    );
    right.set_width(right_width);
    add(&mut left, &mut right);
    let height = left.min_rect().height().max(right.min_rect().height());
    ui.advance_cursor_after_rect(Rect::from_min_size(
        top_left,
        Vec2::new(left_width + gap + right_width, height),
    ));
}

/// Pick the answers to suggest from in Answers mode.
///
/// When the official answer list still leaves several likely accepted guesses
/// as possible answers, the UI must not trust an answer-only suggestion. It
/// switches to those likely words so weighted ranking can pick a separating
/// guess or the most likely answer. Opening positions keep the cached starter
/// order, and a single official answer with no likely rival stays unchanged.
fn likely_answer_override(
    dictionary: DictionaryChoice,
    len: usize,
    feedbacks_empty: bool,
    clues_empty: bool,
    candidates: &[String],
    likely_words: Vec<String>,
) -> Option<Vec<String>> {
    if dictionary != DictionaryChoice::Answers || len != 5 {
        return None;
    }
    let opening = feedbacks_empty && clues_empty;
    if opening {
        return None;
    }
    let multiple_likely = likely_words.len() >= 2;
    let lone_likely_rival = candidates.len() <= 1
        && likely_words.len() == 1
        && candidates.first() != likely_words.first();
    if multiple_likely || lone_likely_rival {
        Some(likely_words)
    } else {
        None
    }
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
    fn likely_override_rejects_answer_only_suggestions_after_feedback() {
        let official = vec!["nexus".to_owned()];
        let likely = vec!["menus".to_owned(), "genus".to_owned(), "nexus".to_owned()];
        let picked = likely_answer_override(
            DictionaryChoice::Answers,
            5,
            false,
            true,
            &official,
            likely.clone(),
        );
        assert_eq!(picked, Some(likely));

        // A single likely rival replaces a lone official answer.
        let picked = likely_answer_override(
            DictionaryChoice::Answers,
            5,
            false,
            false,
            &["nexus".to_owned()],
            vec!["genus".to_owned()],
        );
        assert_eq!(picked, Some(vec!["genus".to_owned()]));

        // An empty official list still offers a likely answer.
        let picked = likely_answer_override(
            DictionaryChoice::Answers,
            5,
            false,
            false,
            &[],
            vec!["genus".to_owned()],
        );
        assert_eq!(picked, Some(vec!["genus".to_owned()]));
    }

    #[test]
    fn likely_override_keeps_safe_and_opening_states() {
        let official = vec!["crane".to_owned()];
        // Opening position keeps the cached starter order.
        assert_eq!(
            likely_answer_override(
                DictionaryChoice::Answers,
                5,
                true,
                true,
                &official,
                vec!["crane".to_owned(), "slate".to_owned()],
            ),
            None
        );
        // One official answer that is also the only likely word is safe.
        assert_eq!(
            likely_answer_override(
                DictionaryChoice::Answers,
                5,
                false,
                true,
                &official,
                vec!["crane".to_owned()],
            ),
            None
        );
        // One likely word among several rare official answers is not enough to override.
        assert_eq!(
            likely_answer_override(
                DictionaryChoice::Answers,
                5,
                false,
                true,
                &["crane".to_owned(), "klutz".to_owned()],
                vec!["crane".to_owned()],
            ),
            None
        );
        // Other dictionaries keep their own rules.
        for dictionary in [
            DictionaryChoice::Guesses,
            DictionaryChoice::Likely,
            DictionaryChoice::Custom,
        ] {
            assert_eq!(
                likely_answer_override(
                    dictionary,
                    5,
                    false,
                    true,
                    &official,
                    vec!["crane".to_owned(), "trace".to_owned()],
                ),
                None
            );
        }
    }

    #[test]
    fn likely_override_applies_to_clue_only_states_and_five_letter_answers() {
        let official = vec!["nexus".to_owned()];
        let likely = vec!["menus".to_owned(), "genus".to_owned()];
        // Clues without feedback are still past the opening state.
        assert_eq!(
            likely_answer_override(
                DictionaryChoice::Answers,
                5,
                true,
                false,
                &official,
                likely.clone(),
            ),
            Some(likely.clone())
        );
        // Other word lengths keep their own candidate lists.
        for len in [3, 4, 6, 10] {
            assert_eq!(
                likely_answer_override(
                    DictionaryChoice::Answers,
                    len,
                    false,
                    false,
                    &official,
                    likely.clone(),
                ),
                None
            );
        }
        // No likely words means nothing to override with.
        assert_eq!(
            likely_answer_override(
                DictionaryChoice::Answers,
                5,
                false,
                false,
                &official,
                Vec::new(),
            ),
            None
        );
    }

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
    fn feedback_rows_cycle_grey_yellow_green_and_back() {
        let mut state = Cell::Gray;
        for expected in [Cell::Yellow, Cell::Green, Cell::Gray] {
            state = FeedbackRow::cycle_cell(state);
            assert_eq!(state, expected);
        }
    }

    #[test]
    fn new_feedback_rows_default_to_grey_and_become_constraints() {
        let draft = FeedbackRow::draft("crane".to_owned(), 5);
        assert!(draft.cells.iter().all(|cell| *cell == Cell::Gray));
        assert_eq!(draft.to_feedback().unwrap().pattern.to_string(), "XXXXX");
    }

    #[test]
    fn clues_deduce_green_and_yellow_cells() {
        let clues = parse_masks("_R___\nO_OOO").unwrap();
        let constraints = Constraints::build(5, &clues, &[]);
        assert_eq!(deduced_cell(&constraints, 5, 1, b'r'), Some(Cell::Green));
        assert_eq!(deduced_cell(&constraints, 5, 0, b'r'), Some(Cell::Yellow));
        assert_eq!(deduced_cell(&constraints, 5, 0, b'o'), Some(Cell::Yellow));
        assert_eq!(deduced_cell(&constraints, 5, 0, b'z'), None);
    }

    #[test]
    fn feedback_generates_letter_clues_for_the_clues_tab() {
        let feedbacks = vec![GuessFeedback::from_symbols("crane", "GYXXX").unwrap()];
        let clues = derive_feedback_clues(5, &feedbacks);
        let clue = |letter: u8| {
            clues
                .iter()
                .find(|derived| derived.clue.letter == letter)
                .unwrap()
        };

        let c = clue(b'c');
        assert_eq!(c.clue.presence, Presence::Required);
        assert_eq!(c.fixed, 1);
        assert!(c.clue.is_allowed(0));

        let r = clue(b'r');
        assert_eq!(r.clue.presence, Presence::Required);
        assert!(!r.clue.is_allowed(1));

        let a = clue(b'a');
        assert_eq!(a.clue.presence, Presence::Absent);
        assert_eq!(a.clue.allowed, 0);
    }
}
