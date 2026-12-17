//! Generate the compile-time opening-book cache in `OUT_DIR/opening_book.tsv`
//! and the starter ranking in `OUT_DIR/starter_rankings.tsv`.
//!
//! The cache covers two answer universes:
//! - `answers`: the official 2,015 answers, with a full cached decision tree
//!   and top-two recommendations for the requested starter words.
//! - `accepted`: all 14,855 accepted guesses as possible future answers, with
//!   the top-two cached next guesses for each first feedback pattern of common
//!   starter words.
//!
//! Answer-tree recommendations use a depth-2 expected-value search: each
//! recommendation is scored over the current guess plus one optimized follow-up
//! guess, then an entropy-based estimate fills in the rest of the tree. The
//! search considers the top 25 greedy guesses at the current decision and the
//! candidate answers plus 50 greedy probe words at deeper decisions.

#[path = "src/ranking.rs"]
mod ranking;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const TREE_STARTERS: &[&str] = &[
    "salet", "trace", "crane", "crate", "slate", "stare", "adieu", "raise", "trope", "audio",
    "train",
];
const ACCEPTED_STARTERS: &[&str] = &["salet", "soare", "adieu"];

/// Number of guess layers searched from each decision point.
/// Depth 2 means the recommended guess plus one optimized follow-up guess.
const SEARCH_DEPTH: usize = 2;
/// Number of top greedy guesses scored by the depth-limited search.
const SEARCH_WINDOW: usize = ranking::LOOKAHEAD_WINDOW;
/// Number of greedy probe words added to candidate answers at deeper layers.
const SEARCH_PROBES: usize = 50;

fn read_words(path: &PathBuf, length: usize) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_else(|error| {
        panic!("cannot read {}: {error}", path.display());
    });
    let mut set = BTreeSet::new();
    for line in text.lines() {
        let word = line.trim().to_ascii_lowercase();
        if word.len() == length && word.bytes().all(|byte| byte.is_ascii_lowercase()) {
            set.insert(word);
        }
    }
    set.into_iter().collect()
}

struct ScoredGuess<'a> {
    guess: &'a str,
    metrics: ranking::GreedyMetrics,
    is_candidate: bool,
}

/// Return the best one or two next guesses, in ranked order, using one-step
/// lookahead. Used by the accepted-guess first-level maps.
fn select_ranked_guesses(candidates: &[String], guesses: &[String], limit: usize) -> Vec<String> {
    if candidates.is_empty() || limit == 0 {
        return Vec::new();
    }
    if candidates.len() == 1 {
        return vec![guesses
            .iter()
            .find(|guess| guess.as_str() == candidates[0].as_str())
            .cloned()
            .unwrap_or_else(|| candidates[0].clone())];
    }
    let candidate_set: HashSet<&str> = candidates.iter().map(String::as_str).collect();
    let entropy_terms = ranking::entropy_table(candidates.len());
    let mut scored: Vec<ScoredGuess> = guesses
        .iter()
        .map(|guess| ScoredGuess {
            guess: guess.as_str(),
            metrics: ranking::greedy_metrics_with_table(guess, candidates, &entropy_terms),
            is_candidate: candidate_set.contains(guess.as_str()),
        })
        .collect();
    let compare = |left: &ScoredGuess, right: &ScoredGuess| {
        ranking::compare_metrics(
            left.guess,
            &left.metrics,
            left.is_candidate,
            right.guess,
            &right.metrics,
            right.is_candidate,
        )
    };
    let window = scored.len().min(ranking::LOOKAHEAD_WINDOW.max(limit));
    if scored.len() > window {
        scored.select_nth_unstable_by(window, compare);
        scored.truncate(window);
    }
    scored.sort_by(compare);

    let mut ranked: Vec<(f64, usize, String)> = scored
        .iter()
        .take(window)
        .enumerate()
        .map(|(order, entry)| {
            (
                ranking::lookahead_cost(entry.guess, candidates),
                order,
                entry.guess.to_owned(),
            )
        })
        .collect();
    ranked.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
    });
    ranked.truncate(limit);
    ranked.into_iter().map(|(_, _, guess)| guess).collect()
}

fn encode_path(path: &[u8]) -> String {
    let mut out = String::with_capacity(path.len() * 2);
    for code in path {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{code:02x}");
    }
    out
}

struct Row {
    universe: &'static str,
    starter: &'static str,
    path: String,
    rank: u8,
    guess: String,
}

fn partition(candidates: &[String], guess: &str) -> Vec<(u32, Vec<String>)> {
    let mut buckets: Vec<(u32, Vec<String>)> = Vec::new();
    for answer in candidates {
        let code = ranking::score_code(guess.as_bytes(), answer.as_bytes());
        if let Some((_, bucket)) = buckets.iter_mut().find(|(existing, _)| *existing == code) {
            bucket.push(answer.clone());
        } else {
            buckets.push((code, vec![answer.clone()]));
        }
    }
    buckets
}

type Hist = Vec<u64>;

fn add_hist(hist: &mut Hist, depth: usize, count: u64) {
    if count == 0 {
        return;
    }
    if hist.len() <= depth {
        hist.resize(depth + 1, 0);
    }
    hist[depth] += count;
}

fn add_shifted(hist: &mut Hist, child: &Hist, shift: usize) {
    for (depth, &count) in child.iter().enumerate().skip(1) {
        if count > 0 {
            add_hist(hist, depth + shift, count);
        }
    }
}

const FIVE_LETTER_PATTERNS: usize = 243;
const GREEN_CODE: u8 = 242;

/// Official answers indexed for repeated pattern lookups and depth-limited search.
struct AnswerData<'a> {
    answers: &'a [String],
    guesses: &'a [String],
    n_answers: usize,
    patterns: Vec<u8>,
    guess_answer: Vec<Option<usize>>,
    answer_guess: Vec<usize>,
}

impl<'a> AnswerData<'a> {
    fn new(answers: &'a [String], guesses: &'a [String]) -> Self {
        let n_answers = answers.len();
        let workers = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .min(guesses.len().max(1));
        let chunk_size = guesses.len().div_ceil(workers).max(1);
        let patterns = std::thread::scope(|scope| {
            let handles: Vec<_> = guesses
                .chunks(chunk_size)
                .map(|chunk| {
                    scope.spawn(move || {
                        let mut local = Vec::with_capacity(chunk.len() * n_answers);
                        for guess in chunk {
                            let guess_bytes = guess.as_bytes();
                            for answer in answers {
                                local.push(
                                    ranking::score_code(guess_bytes, answer.as_bytes()) as u8,
                                );
                            }
                        }
                        local
                    })
                })
                .collect();
            let mut table = Vec::with_capacity(guesses.len() * n_answers);
            for handle in handles {
                table.extend(handle.join().expect("pattern table generator panicked"));
            }
            table
        });
        let guess_answer: Vec<Option<usize>> = guesses
            .iter()
            .map(|guess| answers.binary_search(guess).ok())
            .collect();
        let answer_guess: Vec<usize> = answers
            .iter()
            .map(|answer| {
                guesses
                    .binary_search(answer)
                    .expect("official answer must be in accepted guesses")
            })
            .collect();
        Self {
            answers,
            guesses,
            n_answers,
            patterns,
            guess_answer,
            answer_guess,
        }
    }

    #[inline]
    fn pattern(&self, guess_index: usize, answer_index: u32) -> u8 {
        self.patterns[guess_index * self.n_answers + answer_index as usize]
    }
}

fn partition_indices(
    data: &AnswerData,
    candidates: &[u32],
    guess_index: usize,
) -> Vec<(u8, Vec<u32>)> {
    let mut buckets: [Vec<u32>; FIVE_LETTER_PATTERNS] = std::array::from_fn(|_| Vec::new());
    let mut touched = [0u8; FIVE_LETTER_PATTERNS];
    let mut touched_count = 0usize;
    for &answer_index in candidates {
        let code = data.pattern(guess_index, answer_index) as usize;
        if buckets[code].is_empty() {
            touched[touched_count] = code as u8;
            touched_count += 1;
        }
        buckets[code].push(answer_index);
    }
    touched[..touched_count]
        .iter()
        .map(|&code| (code, std::mem::take(&mut buckets[code as usize])))
        .collect()
}

fn greedy_metrics_indexed(
    data: &AnswerData,
    candidates: &[u32],
    guess_index: usize,
    entropy_terms: &[f64],
) -> ranking::GreedyMetrics {
    let mut counts = [0u16; FIVE_LETTER_PATTERNS];
    let mut touched = [0u8; FIVE_LETTER_PATTERNS];
    let mut touched_count = 0usize;
    for &answer_index in candidates {
        let code = data.pattern(guess_index, answer_index) as usize;
        if counts[code] == 0 {
            touched[touched_count] = code as u8;
            touched_count += 1;
        }
        counts[code] += 1;
    }
    let total = candidates.len() as f64;
    let mut entropy_bits = 0.0f64;
    let mut expected_remaining = 0.0f64;
    let mut worst_case = 0usize;
    for &code in &touched[..touched_count] {
        let count = counts[code as usize] as usize;
        counts[code as usize] = 0;
        let count_f = count as f64;
        entropy_bits += entropy_terms[count];
        expected_remaining += (count_f / total) * count_f;
        worst_case = worst_case.max(count);
    }
    ranking::GreedyMetrics {
        entropy_bits: entropy_bits + 0.0,
        expected_remaining,
        worst_case,
    }
}

struct IndexedCand {
    guess_index: usize,
    metrics: ranking::GreedyMetrics,
    is_candidate: bool,
}

fn rank_greedy_indexed(data: &AnswerData, candidates: &[u32], limit: usize) -> Vec<IndexedCand> {
    let entropy_terms = ranking::entropy_table(candidates.len());
    let mut in_candidates = vec![false; data.n_answers];
    for &answer_index in candidates {
        in_candidates[answer_index as usize] = true;
    }
    let mut scored: Vec<IndexedCand> = (0..data.guesses.len())
        .map(|guess_index| IndexedCand {
            guess_index,
            metrics: greedy_metrics_indexed(data, candidates, guess_index, &entropy_terms),
            is_candidate: data.guess_answer[guess_index]
                .is_some_and(|answer_index| in_candidates[answer_index]),
        })
        .collect();
    let compare = |left: &IndexedCand, right: &IndexedCand| {
        ranking::compare_metrics(
            &data.guesses[left.guess_index],
            &left.metrics,
            left.is_candidate,
            &data.guesses[right.guess_index],
            &right.metrics,
            right.is_candidate,
        )
    };
    let window = scored.len().min(limit);
    if scored.len() > window {
        scored.select_nth_unstable_by(window, compare);
        scored.truncate(window);
    }
    scored.sort_by(compare);
    scored
}

type DeepMemo = HashMap<(u8, Vec<u32>), f64>;

fn leaf_estimate(data: &AnswerData, candidates: &[u32], probes: &[usize]) -> f64 {
    let n = candidates.len();
    if n <= 1 {
        return 1.0;
    }
    let entropy_terms = ranking::entropy_table(n);
    let mut counts = [0u16; FIVE_LETTER_PATTERNS];
    let mut touched = [0u8; FIVE_LETTER_PATTERNS];
    let mut best_entropy = 0.0f64;
    let mut try_guess = |guess_index: usize| {
        let mut touched_count = 0usize;
        for &answer_index in candidates {
            let code = data.pattern(guess_index, answer_index) as usize;
            if counts[code] == 0 {
                touched[touched_count] = code as u8;
                touched_count += 1;
            }
            counts[code] += 1;
        }
        let mut entropy = 0.0f64;
        for &code in &touched[..touched_count] {
            let count = counts[code as usize] as usize;
            counts[code as usize] = 0;
            entropy += entropy_terms[count];
        }
        if entropy > best_entropy {
            best_entropy = entropy;
        }
    };
    for &answer_index in candidates {
        try_guess(data.answer_guess[answer_index as usize]);
    }
    for &probe in probes {
        try_guess(probe);
    }
    ranking::expected_after_entropy(best_entropy)
}

/// Sum of future guesses from `candidates`, searching up to `depth` guess layers.
/// Depth 0 uses the entropy-based leaf estimate.
fn solve_sum(
    data: &AnswerData,
    candidates: &[u32],
    depth: usize,
    probes: &[usize],
    memo: &mut DeepMemo,
) -> f64 {
    let n = candidates.len();
    if n <= 1 {
        return 1.0;
    }
    if depth == 0 {
        return n as f64 * leaf_estimate(data, candidates, probes);
    }
    let key = (depth as u8, candidates.to_vec());
    if let Some(&value) = memo.get(&key) {
        return value;
    }
    let mut guesses = Vec::with_capacity(n + probes.len());
    for &answer_index in candidates {
        guesses.push(data.answer_guess[answer_index as usize]);
    }
    for &probe in probes {
        if !guesses.contains(&probe) {
            guesses.push(probe);
        }
    }
    let mut best = f64::INFINITY;
    for guess_index in guesses {
        let value = evaluate_guess(data, candidates, guess_index, depth, probes, memo);
        if value < best {
            best = value;
        }
    }
    memo.insert(key, best);
    best
}

fn evaluate_guess(
    data: &AnswerData,
    candidates: &[u32],
    guess_index: usize,
    depth: usize,
    probes: &[usize],
    memo: &mut DeepMemo,
) -> f64 {
    let mut total = 0.0f64;
    let green_answer = data.guess_answer[guess_index];
    for (code, bucket) in partition_indices(data, candidates, guess_index) {
        if code == GREEN_CODE
            && green_answer
                .is_some_and(|answer_index| bucket.len() == 1 && bucket[0] as usize == answer_index)
        {
            total += 1.0;
            continue;
        }
        total += bucket.len() as f64;
        total += solve_sum(data, &bucket, depth.saturating_sub(1), probes, memo);
    }
    total
}

/// Select the best two guesses by depth-limited expected-value search.
fn select_deep_guesses(
    data: &AnswerData,
    candidates: &[u32],
    probes: &[usize],
    memo: &mut DeepMemo,
) -> Vec<usize> {
    if candidates.len() == 1 {
        return vec![data.answer_guess[candidates[0] as usize]];
    }
    if candidates.len() == 2 {
        return vec![
            data.answer_guess[candidates[0] as usize],
            data.answer_guess[candidates[1] as usize],
        ];
    }
    let top = rank_greedy_indexed(data, candidates, SEARCH_WINDOW);
    let mut evaluated: Vec<(f64, usize, usize)> = top
        .iter()
        .enumerate()
        .map(|(order, candidate)| {
            let cost = evaluate_guess(
                data,
                candidates,
                candidate.guess_index,
                SEARCH_DEPTH,
                probes,
                memo,
            );
            (cost, order, candidate.guess_index)
        })
        .collect();
    evaluated.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
    });
    evaluated
        .into_iter()
        .take(2)
        .map(|(_, _, guess_index)| guess_index)
        .collect()
}

fn add_answer_tree_node(
    data: &AnswerData,
    starter: &'static str,
    candidates: &[u32],
    path: &mut Vec<u8>,
    rows: &mut Vec<Row>,
    probes: &[usize],
    memo: &mut DeepMemo,
) -> Hist {
    let ranked = select_deep_guesses(data, candidates, probes, memo);
    let guess_index = ranked[0];
    for (index, &candidate_guess) in ranked.iter().enumerate() {
        rows.push(Row {
            universe: "answers",
            starter,
            path: encode_path(path),
            rank: (index + 1) as u8,
            guess: data.guesses[candidate_guess].clone(),
        });
    }
    if candidates.len() <= 1 {
        let mut hist = Vec::new();
        add_hist(&mut hist, 1, 1);
        return hist;
    }

    let mut hist = Vec::new();
    for (code, bucket) in partition_indices(data, candidates, guess_index) {
        if code == GREEN_CODE {
            add_hist(&mut hist, 1, bucket.len() as u64);
            continue;
        }
        path.push(code);
        let child = add_answer_tree_node(data, starter, &bucket, path, rows, probes, memo);
        path.pop();
        add_shifted(&mut hist, &child, 1);
    }
    hist
}

fn build_answer_tree_rows(
    data: &AnswerData,
    starter: &'static str,
    rows: &mut Vec<Row>,
    probes: &[usize],
    memo: &mut DeepMemo,
) -> Hist {
    let starter_index = data
        .guesses
        .binary_search_by(|guess| guess.as_str().cmp(starter))
        .unwrap_or_else(|_| panic!("starter {starter} must be in accepted guesses"));
    rows.push(Row {
        universe: "answers",
        starter,
        path: String::new(),
        rank: 1,
        guess: starter.to_owned(),
    });
    let all_candidates: Vec<u32> = (0..data.answers.len() as u32).collect();
    let mut hist = Vec::new();
    for (code, bucket) in partition_indices(data, &all_candidates, starter_index) {
        if code == GREEN_CODE {
            add_hist(&mut hist, 1, bucket.len() as u64);
            continue;
        }
        let mut path = vec![code];
        let child = add_answer_tree_node(data, starter, &bucket, &mut path, rows, probes, memo);
        add_shifted(&mut hist, &child, 1);
    }
    hist
}

struct StarterRankingBuild {
    starter: &'static str,
    answers: usize,
    total_guesses: u64,
    expected_guesses: f64,
    max_guesses: usize,
    failures_over_six: u64,
    histogram: Vec<u64>,
}

impl StarterRankingBuild {
    fn from_hist(starter: &'static str, answers: usize, hist: Hist) -> Self {
        let counted: u64 = hist.iter().skip(1).sum();
        assert_eq!(
            counted, answers as u64,
            "{starter} tree must cover every answer"
        );
        let total_guesses = hist
            .iter()
            .enumerate()
            .map(|(guesses, &count)| guesses as u64 * count)
            .sum();
        let max_guesses = hist.iter().rposition(|&count| count > 0).unwrap_or(0);
        let failures_over_six = hist.iter().enumerate().skip(7).map(|(_, &c)| c).sum();
        Self {
            starter,
            answers,
            total_guesses,
            expected_guesses: total_guesses as f64 / answers as f64,
            max_guesses,
            failures_over_six,
            histogram: hist.into_iter().skip(1).collect(),
        }
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets = manifest_dir.join("../../assets/words");
    let answers_path = assets.join("wordle_answers.txt");
    let guesses_path = assets.join("wordle_guesses.txt");
    println!("cargo:rerun-if-changed={}", answers_path.display());
    println!("cargo:rerun-if-changed={}", guesses_path.display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/ranking.rs");

    let answers = read_words(&answers_path, 5);
    let guesses = read_words(&guesses_path, 5);
    let answer_data = AnswerData::new(&answers, &guesses);
    let all_candidates: Vec<u32> = (0..answers.len() as u32).collect();
    let probes: Vec<usize> = rank_greedy_indexed(&answer_data, &all_candidates, SEARCH_PROBES)
        .into_iter()
        .map(|candidate| candidate.guess_index)
        .collect();

    let mut rows: Vec<Row> = Vec::new();
    let mut rankings: Vec<StarterRankingBuild> = Vec::new();
    // Full decision trees (with top-two recommendations per node) for the
    // requested starter words, using depth-2 expected-value search.
    std::thread::scope(|scope| {
        let handles: Vec<_> = TREE_STARTERS
            .iter()
            .map(|&starter| {
                let answer_data = &answer_data;
                let probes = &probes;
                scope.spawn(move || {
                    let mut local = Vec::new();
                    let mut memo = DeepMemo::new();
                    let hist =
                        build_answer_tree_rows(answer_data, starter, &mut local, probes, &mut memo);
                    (
                        local,
                        StarterRankingBuild::from_hist(starter, answer_data.answers.len(), hist),
                    )
                })
            })
            .collect();
        for handle in handles {
            let (local_rows, ranking) = handle.join().expect("answer tree generator panicked");
            rows.extend(local_rows);
            rankings.push(ranking);
        }
    });

    // One-step feedback maps for all accepted guesses as future answers.
    let green_code = 3u32.pow(5) - 1;
    let mut accepted_roots = Vec::new();
    let mut jobs: Vec<(String, Vec<String>)> = Vec::new();
    for &starter in ACCEPTED_STARTERS {
        accepted_roots.push(Row {
            universe: "accepted",
            starter,
            path: String::new(),
            rank: 1,
            guess: starter.to_owned(),
        });
        for (code, bucket) in partition(&guesses, starter) {
            if code == green_code || bucket.is_empty() {
                continue;
            }
            if bucket.len() == 1 {
                accepted_roots.push(Row {
                    universe: "accepted",
                    starter,
                    path: encode_path(&[code as u8]),
                    rank: 1,
                    guess: bucket[0].clone(),
                });
            } else {
                jobs.push((format!("{}:{code:02x}", starter), bucket));
            }
        }
    }
    let next_job = AtomicUsize::new(0);
    let job_results: Mutex<Vec<Row>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .min(jobs.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let jobs = &jobs;
            let next_job = &next_job;
            let job_results = &job_results;
            let guesses = &guesses;
            scope.spawn(move || {
                let mut local = Vec::new();
                loop {
                    let index = next_job.fetch_add(1, Ordering::Relaxed);
                    let Some((key, bucket)) = jobs.get(index) else {
                        break;
                    };
                    let (starter, path) = key.split_once(':').expect("accepted job key");
                    let starter = ACCEPTED_STARTERS
                        .iter()
                        .copied()
                        .find(|name| *name == starter)
                        .expect("accepted starter");
                    for (rank_index, guess) in select_ranked_guesses(bucket, guesses, 2)
                        .into_iter()
                        .enumerate()
                    {
                        local.push(Row {
                            universe: "accepted",
                            starter,
                            path: path.to_owned(),
                            rank: (rank_index + 1) as u8,
                            guess,
                        });
                    }
                }
                job_results.lock().expect("job result lock").extend(local);
            });
        }
    });
    rows.extend(accepted_roots);
    rows.extend(job_results.into_inner().expect("job results"));

    rankings.sort_by(|left, right| {
        left.expected_guesses
            .total_cmp(&right.expected_guesses)
            .then_with(|| left.failures_over_six.cmp(&right.failures_over_six))
            .then_with(|| left.max_guesses.cmp(&right.max_guesses))
            .then_with(|| left.starter.cmp(right.starter))
    });

    rows.sort_by(|left, right| {
        left.universe
            .cmp(right.universe)
            .then_with(|| left.starter.cmp(right.starter))
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.rank.cmp(&right.rank))
            .then_with(|| left.guess.cmp(&right.guess))
    });
    rows.dedup_by(|left, right| {
        left.universe == right.universe
            && left.starter == right.starter
            && left.path == right.path
            && left.rank == right.rank
    });

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let mut output = String::new();
    for row in rows {
        output.push_str(row.universe);
        output.push('\t');
        output.push_str(row.starter);
        output.push('\t');
        output.push_str(&row.path);
        output.push('\t');
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{}\t{}", row.rank, row.guess);
        output.push('\n');
    }
    fs::write(out_dir.join("opening_book.tsv"), output)
        .expect("failed to write opening book cache");

    let mut ranking_output = String::new();
    for (index, ranking) in rankings.iter().enumerate() {
        use std::fmt::Write as _;
        let _ = write!(
            &mut ranking_output,
            "{}\t{}\t{}\t{}\t{}\t{}\t",
            index + 1,
            ranking.starter,
            ranking.answers,
            ranking.total_guesses,
            ranking.max_guesses,
            ranking.failures_over_six
        );
        for (bucket_depth, count) in ranking.histogram.iter().enumerate() {
            if bucket_depth > 0 {
                ranking_output.push(',');
            }
            let _ = write!(&mut ranking_output, "{count}");
        }
        ranking_output.push('\n');
    }
    fs::write(out_dir.join("starter_rankings.tsv"), ranking_output)
        .expect("failed to write starter rankings");
}
