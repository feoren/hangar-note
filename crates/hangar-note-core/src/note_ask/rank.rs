//! Which notes and passages belong to a question (ADR 0070): pure functions over texts, without
//! any model. A note counts by the words of the question it holds (rare words more, its title
//! most), by how many of them it holds, by how close they stand, and a little by how recently it
//! was changed.

use std::collections::HashSet;

use super::text::fold;
use super::Passage;

/// The most words of a question that are looked for; a sentence without spaces has a pair for
/// nearly every character.
const MAX_TERMS: usize = 64;
/// A block longer than this is cut into pieces of lines.
const BLOCK_CHARS: usize = 700;
/// A longer word is no compound of a language; its parts would only cost time.
const MAX_COMPOUND: usize = 40;
/// What a near form or a part of a compound counts beside the word itself.
const WEAK: f64 = 0.4;
/// The shortest part of a compound in the question that is looked for by itself.
const MIN_PART: usize = 5;
/// A note far below the best one is left out.
const CUTOFF: f64 = 0.25;
/// How much the question before counts beside the question now.
const EARLIER_WEIGHT: f64 = 0.4;
/// A length in bytes around which a note counts as neither short nor long.
const USUAL_BYTES: f64 = 1_200.0;

/// Words that say nothing about what is looked for, folded, in the app's languages.
const FILLERS: &str = "a an and are as at be but by can did do does for from had has have how i in is it me my of on or our \
the their there these this to was we were what when where which who why will with you your \
aber als am an auch auf aus bei bin bis das dass dein der die den dem des du ein eine einem einen einer es fur gibt hab habe haben hat ich im in ist mein meine mit nach nicht noch oder sich sie sind so uber um und uns von vor wann war warum was weil wenn wer wie wieder will wir wo zu zum zur \
al de del el en es la las lo los un una y que por para con mi sus cuando donde como cual \
au aux ce ces dans des du elle est et il je le les leur mais mes mon ou par pas pour qui quoi sur une avec quand comment \
che chi come con da dei del della di e gli ho il io la le lo mi nel non per quando dove sono un uno \
o os as um uma do da dos das em no na nao que quando onde como para com meu minha \
czy co dla do i jak jest kiedy gdzie na nie od po sie to w z ze moj \
bir bu da de icin ile ve mi ne zaman nerede nasil var ben \
и в во на не что как где когда это мне мои у о по за из к с а но ли \
και το τα η ο οι των τον την του της σε με για από πότε που πως τι είναι μου να δεν";

/// Words of asking, beside [`FILLERS`].
const ASKING: &str = "should would could shall about tell show any some much many there going go \
muss musst mussen soll sollte sollen kann kannst konnen welche welcher welches welchen wieviel viel \
mein meinen meinem meiner meines dein deine zeig zeige sag sage mal denn bitte gibt \
debo puedo sobre dime cuales cuantos cuanto tengo \
dois peux dis moi quels quelles combien sujet \
devo posso dimmi quali quanto \
diga quais tenho \
musze moge powiedz ktore ktory ile mam \
hakkinda soyle hangi kac \
должен должна могу расскажи какие какой сколько про мой моя \
πρεπει μπορω πες ποια ποσο εχω";

/// Characters that make a pair of a script without spaces say nothing.
const WIDE_FILLER_CHARS: &str = "的了吗呢么个们";
/// Pairs that say nothing by themselves.
const WIDE_FILLERS: &str =
    "什么 时候 我们 一起 这个 哪天 星期 告诉 关于 多少 怎么 一下 请问 哪个 可以 应该 教え 何時";

fn is_wide(c: char) -> bool {
    matches!(u32::from(c),
        0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff)
}

fn is_hiragana(c: char) -> bool {
    ('\u{3040}'..='\u{309f}').contains(&c)
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// Two characters of a script without spaces (or one alone): found anywhere.
    Wide,
    /// Up to three letters: found as a whole word only.
    Short,
    /// A longer word, cut roughly to its stem: found at a word's start, and weaker inside one.
    Word,
}

#[derive(Debug, Clone)]
struct Term {
    /// Spellings that count the same, the stem first.
    forms: Vec<String>,
    /// Beginnings and ends of a long word, which may stand by themselves in a note.
    parts: Vec<String>,
    /// As the person wrote it, for saying why a note was chosen.
    shown: String,
    kind: Kind,
    weight: f64,
}

/// The endings cut off roughly, longest first; the stem keeps at least four characters.
const ENDINGS: [&str; 12] = [
    "ungen", "ings", "ing", "ern", "en", "er", "es", "ed", "e", "n", "s", "r",
];

fn stem(word: &str) -> &str {
    ENDINGS
        .iter()
        .find_map(|end| {
            word.strip_suffix(end)
                .filter(|head| head.chars().count() >= 4)
        })
        .unwrap_or(word)
}

/// The runs of letters and digits of `text`, a script without spaces apart from the others.
fn words(text: &str) -> Vec<(bool, &str)> {
    let mut found = Vec::new();
    let mut start: Option<(usize, bool)> = None;
    for (at, c) in text.char_indices() {
        let wide = is_wide(c);
        let letter = wide || c.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&c);
        if let Some((from, was_wide)) = start {
            if !letter || wide != was_wide {
                found.push((was_wide, &text[from..at]));
                start = None;
            }
        }
        if letter && start.is_none() {
            start = Some((at, wide));
        }
    }
    if let Some((from, wide)) = start {
        found.push((wide, &text[from..]));
    }
    found
}

/// "zahnarzt" and "termin" of "zahnarzttermin": every beginning and end of a long word.
fn parts(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let length = chars.len();
    if !(8..=MAX_COMPOUND).contains(&length) {
        return Vec::new();
    }
    (MIN_PART..=length - 3)
        .flat_map(|size| {
            [
                chars[..size].iter().collect(),
                chars[length - size..].iter().collect(),
            ]
        })
        .collect()
}

fn terms_of(question: &str, weight: f64) -> Vec<Term> {
    let fillers: HashSet<String> = FILLERS
        .split_whitespace()
        .chain(ASKING.split_whitespace())
        .map(fold)
        .collect();
    let mut all: Vec<(Term, bool)> = Vec::new();
    let mut add = |form: String, shown: &str, kind: Kind, filler: bool| {
        if all.iter().any(|(term, _)| term.forms[0] == form) {
            return;
        }
        let mut forms = vec![form];
        // "Mueller" for "Müller", which folds to "muller".
        if kind == Kind::Word {
            let short = forms[0]
                .replace("ae", "a")
                .replace("oe", "o")
                .replace("ue", "u");
            if short != forms[0] {
                forms.push(short);
            }
        }
        let parts = if kind == Kind::Word {
            parts(&forms[0])
        } else {
            Vec::new()
        };
        all.push((
            Term {
                parts,
                forms,
                shown: shown.to_owned(),
                kind,
                weight,
            },
            filler,
        ));
    };
    for (wide, word) in words(question) {
        if wide {
            let chars: Vec<char> = word.chars().collect();
            if chars.len() == 1 {
                let filler = is_hiragana(chars[0]) || "的了是在吗呢么我你个们".contains(chars[0]);
                add(word.to_owned(), word, Kind::Wide, filler);
                continue;
            }
            for pair in chars.windows(2) {
                let text: String = pair.iter().collect();
                let filler = pair.iter().any(|c| WIDE_FILLER_CHARS.contains(*c))
                    || pair.iter().all(|c| is_hiragana(*c))
                    || WIDE_FILLERS.split_whitespace().any(|word| word == text);
                add(text.clone(), &text, Kind::Wide, filler);
            }
            continue;
        }
        let folded = fold(word);
        let length = folded.chars().count();
        let digits = folded.chars().all(|c| c.is_ascii_digit());
        if length < 2 && !digits {
            continue;
        }
        let filler = fillers.contains(&folded);
        if length <= 3 || digits {
            add(folded, word, Kind::Short, filler);
        } else {
            add(stem(&folded).to_owned(), word, Kind::Word, filler);
        }
    }
    // Filler words count only when a question holds nothing else worth looking for.
    let meant = all.iter().any(|(_, filler)| !filler);
    all.into_iter()
        .filter(|(_, filler)| !(meant && *filler))
        .map(|(term, _)| term)
        .collect()
}

fn starts_word(text: &str, at: usize) -> bool {
    !text[..at]
        .chars()
        .next_back()
        .is_some_and(char::is_alphanumeric)
}

/// The word of `text` that starts at byte `at`.
fn word_at(text: &str, at: usize) -> &str {
    let rest = &text[at..];
    let end = rest
        .find(|c: char| !c.is_alphanumeric())
        .unwrap_or(rest.len());
    &rest[..end]
}

/// Another ending of the same word ("spotkaniu", "spotkanie"), or a part of the question's
/// compound standing by itself: [`WEAK`], so it never pushes out the word itself.
fn near_form(term: &Term, text: &str) -> f64 {
    if term.kind != Kind::Word {
        return 0.0;
    }
    let word = &term.forms[0];
    let length = word.chars().count();
    if length >= MIN_PART {
        let least = length.saturating_sub(3).max(4);
        let end = word
            .char_indices()
            .nth(least)
            .map_or(word.len(), |(at, _)| at);
        let head = &word[..end];
        let same = |found: &str| {
            let common = word
                .chars()
                .zip(found.chars())
                .take_while(|(a, b)| a == b)
                .count();
            found.chars().count() <= common + 4
        };
        if text
            .match_indices(head)
            .any(|(at, _)| starts_word(text, at) && same(word_at(text, at)))
        {
            return WEAK;
        }
    }
    let found = term.parts.iter().any(|part| {
        text.match_indices(part.as_str())
            .any(|(at, _)| starts_word(text, at) && word_at(text, at).len() <= part.len() + 3)
    });
    if found {
        WEAK
    } else {
        0.0
    }
}

/// How often `term` stands in the folded `text`; a place inside a longer word counts half, a
/// near form alone [`WEAK`].
fn occurrences(term: &Term, text: &str) -> f64 {
    let mut best = 0.0_f64;
    for form in &term.forms {
        let mut count = 0.0;
        for (at, found) in text.match_indices(form.as_str()) {
            let starts = starts_word(text, at);
            count += match term.kind {
                Kind::Wide => 1.0,
                Kind::Short => {
                    let ends = !text[at + found.len()..]
                        .chars()
                        .next()
                        .is_some_and(char::is_alphanumeric);
                    f64::from(u8::from(starts && ends))
                }
                Kind::Word if starts => 1.0,
                // A part of a compound ("Zahnarzttermin"), only for a stem long enough.
                Kind::Word if form.len() >= 5 => 0.5,
                Kind::Word => 0.0,
            };
            // Enough to know: more changes next to nothing.
            if count >= 20.0 {
                break;
            }
        }
        best = best.max(count);
    }
    if best == 0.0 {
        near_form(term, text)
    } else {
        best
    }
}

/// What one note holds of a question.
#[derive(Debug, Clone)]
pub struct Stats {
    tf: Vec<f64>,
    /// How well each word stands in the title, 0 to 1.
    title: Vec<f64>,
    bytes: usize,
    /// The share of the words that stand together in one paragraph.
    near: f64,
    updated_at: Option<u64>,
}

/// A question as it is looked for.
pub struct Query {
    terms: Vec<Term>,
}

impl Query {
    /// `earlier`: the question before, which counts weaker, so a follow-up finds its subject.
    pub fn new(question: &str, earlier: &str) -> Self {
        let mut terms = terms_of(question, 1.0);
        for term in terms_of(earlier, EARLIER_WEIGHT) {
            if !terms.iter().any(|each| each.forms[0] == term.forms[0]) {
                terms.push(term);
            }
        }
        terms.truncate(MAX_TERMS);
        Self { terms }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// The words of the question found in `title` or `text`, as the person wrote them.
    pub fn matched(&self, title: &str, text: &str) -> Vec<String> {
        let (title, text) = (fold(title), fold(text));
        self.terms
            .iter()
            .filter(|term| occurrences(term, &title) > 0.0 || occurrences(term, &text) > 0.0)
            .map(|term| term.shown.clone())
            .collect()
    }

    /// `None`: the note holds none of the words. `text` is the note as it may be sent.
    #[cfg(test)]
    pub fn stats(&self, title: &str, text: &str, updated_at: Option<u64>) -> Option<Stats> {
        self.stats_until(title, text, updated_at, &|| false)
    }

    /// [`Query::stats`], `None` too once `cancelled` said to stop.
    pub fn stats_until(
        &self,
        title: &str,
        text: &str,
        updated_at: Option<u64>,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<Stats> {
        let title = fold(title);
        let body = fold(text);
        let tf = self
            .terms
            .iter()
            .map(|t| (!cancelled()).then(|| occurrences(t, &body)))
            .collect::<Option<Vec<f64>>>()?;
        let in_title: Vec<f64> = self
            .terms
            .iter()
            .map(|t| occurrences(t, &title).min(1.0))
            .collect();
        if tf.iter().chain(&in_title).all(|count| *count == 0.0) {
            return None;
        }
        let held: Vec<usize> = (0..self.terms.len()).filter(|i| tf[*i] > 0.0).collect();
        let near = if held.len() < 2 {
            0.0
        } else {
            let most = body
                .split("\n\n")
                .take_while(|_| !cancelled())
                .map(|block| {
                    held.iter()
                        .filter(|i| occurrences(&self.terms[**i], block) > 0.0)
                        .count()
                })
                .max()
                .unwrap_or(0);
            most.saturating_sub(1) as f64 / (self.terms.len() - 1) as f64
        };
        Some(Stats {
            tf,
            title: in_title,
            bytes: text.len(),
            near,
            updated_at,
        })
    }

    /// How rare each word is among `total` notes.
    fn rarity(&self, stats: &[Stats], total: usize) -> Vec<f64> {
        (0..self.terms.len())
            .map(|i| {
                let holding = stats
                    .iter()
                    .filter(|s| s.tf[i] > 0.0 || s.title[i] > 0.0)
                    .count() as f64;
                let total = (total as f64).max(holding);
                (1.0 + (total - holding + 0.5) / (holding + 0.5)).ln()
            })
            .collect()
    }

    /// The places in `stats` of the notes that belong to the question, the best first. `total`:
    /// how many notes were looked at; `now` in milliseconds.
    pub fn rank(&self, stats: &[Stats], total: usize, now: u64) -> Vec<usize> {
        let rarity = self.rarity(stats, total);
        let all: f64 = self.terms.iter().map(|t| t.weight).sum();
        let mut scored: Vec<(f64, usize)> = stats
            .iter()
            .enumerate()
            .map(|(index, note)| {
                let length = 0.25 + 0.75 * note.bytes as f64 / USUAL_BYTES;
                let mut sum = 0.0;
                let mut covered = 0.0;
                for (i, term) in self.terms.iter().enumerate() {
                    let tf = note.tf[i];
                    let body = tf * 2.2 / (tf + 1.2 * length);
                    let title = 2.5 * note.title[i];
                    sum += term.weight * rarity[i] * (body + title);
                    covered += term.weight * tf.min(1.0).max(note.title[i]);
                }
                let age_days = note
                    .updated_at
                    .map_or(10_000.0, |at| now.saturating_sub(at) as f64 / 86_400_000.0);
                let score = sum
                    * (0.5 + covered / all)
                    * (1.0 + 0.5 * note.near)
                    * (1.0 + 0.15 * (-age_days / 90.0).exp());
                (score, index)
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let least = scored.first().map_or(0.0, |best| best.0 * CUTOFF);
        scored
            .into_iter()
            .filter(|(score, _)| *score >= least && *score > 0.0)
            .map(|(_, index)| index)
            .collect()
    }

    /// What of a note goes along, at most `limit` characters; `true` when the note holds more.
    /// A note that fits goes whole. Of a longer one: the paragraphs that hold the words, its
    /// start where the title does, then the paragraphs around these until the room is used.
    /// `text` is the note as it may be sent.
    #[cfg(test)]
    pub fn passages(&self, title: &str, text: &str, limit: usize) -> (Vec<Passage>, bool) {
        self.passages_until(title, text, limit, &|| false)
    }

    /// [`Query::passages`], none once `cancelled` said to stop.
    pub fn passages_until(
        &self,
        title: &str,
        text: &str,
        limit: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> (Vec<Passage>, bool) {
        let blocks = blocks(text);
        let sizes: Vec<usize> = blocks.iter().map(|b| b.text.chars().count() + 2).collect();
        if sizes.iter().sum::<usize>() <= limit {
            return (within(joined(blocks.into_iter()), limit), false);
        }
        let title = fold(title);
        let mut hits: Vec<(f64, usize)> = blocks
            .iter()
            .enumerate()
            .take_while(|_| !cancelled())
            .filter_map(|(index, block)| {
                let folded = fold(&block.text);
                let score: f64 = self
                    .terms
                    .iter()
                    .map(|term| {
                        let count = occurrences(term, &folded);
                        term.weight * count.min(1.0) * (1.0 + count.min(5.0) / 10.0)
                    })
                    .sum();
                (score > 0.0).then_some((score, index))
            })
            .collect();
        if cancelled() {
            return (Vec::new(), true);
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut anchors: Vec<usize> = hits.into_iter().map(|(_, index)| index).collect();
        let titled = self.terms.iter().any(|t| occurrences(t, &title) > 0.0);
        if (titled || anchors.is_empty()) && !anchors.contains(&0) {
            anchors.push(0);
        }
        let mut chosen: Vec<Option<Passage>> = vec![None; blocks.len()];
        let mut left = limit;
        for &index in &anchors {
            if left <= 2 {
                break;
            }
            let text: String = blocks[index].text.chars().take(left - 2).collect();
            left -= text.chars().count() + 2;
            chosen[index] = Some(Passage {
                line: blocks[index].line,
                text,
            });
        }
        for distance in 1..blocks.len() {
            if left <= 2 {
                break;
            }
            for &anchor in &anchors {
                let around = [anchor.checked_add(distance), anchor.checked_sub(distance)];
                for index in around.into_iter().flatten() {
                    if index < blocks.len() && chosen[index].is_none() && sizes[index] <= left {
                        left -= sizes[index];
                        chosen[index] = Some(blocks[index].clone());
                    }
                }
            }
        }
        // Neighbours in the note stay one passage.
        let mut passages = Vec::new();
        let mut run = Vec::new();
        for block in chosen {
            match block {
                Some(block) => run.push(block),
                None => passages.extend(joined(run.drain(..))),
            }
        }
        passages.extend(joined(run.into_iter()));
        (within(passages, limit), true)
    }
}

/// The last word on the limit: what is sent is counted as it is.
fn within(passages: Vec<Passage>, limit: usize) -> Vec<Passage> {
    let mut left = limit;
    passages
        .into_iter()
        .filter_map(|passage| {
            let text: String = passage.text.chars().take(left).collect();
            left -= text.chars().count();
            (!text.is_empty()).then_some(Passage {
                line: passage.line,
                text,
            })
        })
        .collect()
}

/// Blocks that follow each other as one passage, a blank line between them where the note had one
/// or more.
fn joined(blocks: impl Iterator<Item = Passage>) -> Vec<Passage> {
    let mut whole: Option<(usize, Passage)> = None;
    for block in blocks {
        let end = block.line + block.text.matches('\n').count();
        match &mut whole {
            Some((last, passage)) => {
                for _ in (*last..block.line).take(2) {
                    passage.text.push('\n');
                }
                passage.text.push_str(&block.text);
                *last = end;
            }
            None => whole = Some((end, block)),
        }
    }
    whole.map(|(_, passage)| passage).into_iter().collect()
}

/// The paragraphs of `text` with the line each starts at (from 0). A heading stays with what
/// follows it; a long paragraph is cut at its lines, a long line at its characters.
fn blocks(text: &str) -> Vec<Passage> {
    let mut blocks: Vec<Passage> = Vec::new();
    let mut open: Option<Passage> = None;
    let mut size = 0;
    // A blank line between a heading and its text stays, once.
    let mut spaced = false;
    for (line, content) in text.split('\n').enumerate() {
        if content.trim().is_empty() {
            let heading_only = open
                .as_ref()
                .is_some_and(|b| b.text.starts_with('#') && !b.text.contains('\n'));
            if heading_only {
                spaced = true;
            } else {
                blocks.extend(open.take());
            }
            continue;
        }
        let mut rest = content;
        while !rest.is_empty() {
            let end = rest
                .char_indices()
                .nth(BLOCK_CHARS)
                .map_or(rest.len(), |(at, _)| at);
            let (piece, after) = rest.split_at(end);
            rest = after;
            let length = piece.chars().count();
            if size + length > BLOCK_CHARS {
                blocks.extend(open.take());
            }
            match &mut open {
                Some(block) => {
                    if spaced {
                        block.text.push('\n');
                        size += 1;
                    }
                    block.text.push('\n');
                    block.text.push_str(piece);
                    size += length + 1;
                }
                None => {
                    open = Some(Passage {
                        line,
                        text: piece.to_owned(),
                    });
                    size = length;
                }
            }
            spaced = false;
        }
    }
    blocks.extend(open);
    blocks
}
