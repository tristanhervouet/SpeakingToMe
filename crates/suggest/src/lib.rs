//! The suggestions of the keyboard: completes the word being typed, fixes
//! typos, and proposes the next word. Same principle as the open source
//! keyboards (frequencies, distance between keys, pairs of words), own code.
//!
//! Everything is computed on the phone, from the text before the cursor and
//! the habits of the user (see `habits`), and nothing leaves it.

mod dict;
mod habits;

use dict::{Dict, NONE, ln, lower};
use habits::Habits;

/// Cost of one mistake, in natural logarithm of probability.
const MISTAKE: f32 = 5.5;
/// Cost of each letter still to type.
const TO_TYPE: f32 = 0.12;
/// Up to here, only accents, apostrophes and hyphens were left out.
const LIGHT: f32 = 0.42;
/// Candidates kept per dictionary.
const KEEP: usize = 10;

/// Below this score, a word is not worth proposing.
const HOPELESS: f32 = -25.0;

/// Habits make a word of the dictionary at most this much more likely (20 times).
const MOST_GAIN: f32 = 3.0;
/// The score of a word the dictionaries lack.
const OWN_WORD: u8 = 155;

/// French words cut by an apostrophe.
const ELISIONS: [&str; 14] =
    ["c", "d", "j", "l", "m", "n", "s", "t", "qu", "jusqu", "lorsqu", "puisqu", "quoiqu", "presqu"];

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Suggestions {
    /// The word before the cursor, as typed (empty: the next word is proposed).
    pub typed: String,
    /// The best first; never the typed word itself.
    pub words: Vec<String>,
    /// What to write instead of the typed word, when it is surely a typo.
    pub correction: Option<String>,
}

/// A word of a text that was read (`Suggester::check`), placed in UTF-16 units.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub start: u32,
    pub length: u32,
    /// What was meant, the best first; empty when the word is right.
    pub instead: Vec<String>,
}

#[derive(Clone)]
struct Candidate {
    text: String,
    /// As typed so far, the rest still to come or not.
    score: f32,
    /// If this was meant as the whole word: the cost of the mistakes, and the score.
    cost: f32,
    whole: f32,
    /// The same without the habits of the user.
    plain: f32,
}

pub struct Suggester {
    dicts: Vec<Dict>,
    /// The words of the user, and those they type often.
    personal: Dict,
    written: Vec<String>,
    habits: Habits,
    keys: Vec<(char, f32, f32)>,
}

fn fold(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' | 'æ' => 'a',
        'ç' => 'c',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' | 'ì' => 'i',
        'ñ' => 'n',
        'ô' | 'ö' | 'ó' | 'ò' | 'õ' | 'œ' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ÿ' => 'y',
        c => c,
    }
}

fn is_word(c: char) -> bool {
    c.is_alphabetic() || matches!(c, '\'' | '’' | '-')
}

/// The word at the end of the text; `None` inside an address, a number, a tag.
fn current(before: &str) -> Option<&str> {
    let start = before.char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(before.len(), |(i, _)| i);
    let word = &before[start..];
    let left = before[..start].chars().next_back();
    let glued = left.is_some_and(|c| c.is_numeric() || matches!(c, '@' | '#' | '/' | '_' | '\\' | '&' | '='))
        // "www.exa", but not "fin.Puis" after a real sentence.
        || (left == Some('.') && !word.is_empty() && word.chars().next().is_some_and(char::is_lowercase));
    (!glued).then_some(word)
}

impl Context<'_> {
    /// Under which names the habits after these words are kept.
    fn habits(&self) -> Vec<String> {
        let Some(p) = &self.previous else { return Vec::new() };
        let two = self.earlier.as_ref().filter(|_| !p.is_empty()).map(|e| format!("{e} {p}"));
        [p.clone()].into_iter().chain(two).collect()
    }
}

struct Context<'a> {
    /// The word before, `Some("")` at the start of a sentence, `None` after a comma or a number.
    previous: Option<String>,
    /// The one before that, likewise.
    earlier: Option<String>,
    /// The last words, to know the language.
    recent: Vec<&'a str>,
}

fn context(before: &str) -> Context<'_> {
    let mut previous = Some(String::new());
    let mut earlier = None;
    let mut recent = Vec::new();
    let mut start = None;
    for (i, c) in before.char_indices().chain([(before.len(), ' ')]) {
        if is_word(c) {
            start.get_or_insert(i);
            continue;
        }
        if let Some(s) = start.take() {
            let w = before[s..i].trim_matches(['\'', '-']);
            if !w.is_empty() {
                earlier = previous.replace(lower(w));
                recent.push(w);
            }
        }
        match c {
            '.' | '!' | '?' | '…' | '\n' | ':' => (previous, earlier) = (Some(String::new()), None),
            ' ' | '\u{a0}' | '\u{202f}' | '«' | '“' | '"' | '(' => {}
            _ => (previous, earlier) = (None, None),
        }
    }
    let from = recent.len().saturating_sub(8);
    recent.drain(..from);
    Context { previous, earlier, recent }
}

impl Suggester {
    /// `dicts`: files of tools/dict/build.py; the damaged ones are left out.
    /// `rows`: the rows of letters of the keyboard, to know which keys touch.
    pub fn new(dicts: &[Vec<u8>], rows: &[String]) -> Self {
        let mut s = Self {
            dicts: dicts.iter().filter_map(|b| Dict::parse(b)).collect(),
            personal: Dict::from_words(&[]),
            written: Vec::new(),
            habits: Habits::default(),
            keys: Vec::new(),
        };
        s.set_rows(rows);
        s
    }

    pub fn set_rows(&mut self, rows: &[String]) {
        let widest = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0) as f32;
        self.keys = rows
            .iter()
            .enumerate()
            .flat_map(|(y, r)| {
                let left = (widest - r.chars().count() as f32) / 2.0;
                r.chars().enumerate().map(move |(x, c)| (c, left + x as f32, y as f32)).collect::<Vec<_>>()
            })
            .collect();
    }

    /// The words of the user's own dictionary.
    pub fn set_personal(&mut self, words: &[String]) {
        self.written = words.iter().map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect();
        self.refresh();
    }

    /// What `save_habits` gave; `today` counts the days, from any date.
    pub fn load_habits(&mut self, text: &str, today: u32) {
        self.habits = Habits::load(text, today);
        self.refresh();
    }

    pub fn save_habits(&self) -> String {
        self.habits.save()
    }

    /// A word was written: `before` is the text before it. Call `refresh` afterwards.
    /// `weight`: 1 typed, 2 chosen in the bar, -1 taken back.
    pub fn learn(&mut self, before: &str, word: &str, weight: f32, today: u32) {
        let key = lower(word);
        let letters = key.chars().count();
        if letters > 30 || !key.chars().all(is_word) || !key.chars().any(char::is_alphabetic) || key.starts_with(['\'', '-']) || key.ends_with(['\'', '-']) {
            return;
        }
        let ctx = context(before);
        let form = if let Some((form, _)) = self.usual(&key) {
            form.to_string()
        } else if self.composed(&key) {
            key
        } else if letters < 3 {
            return;
        } else {
            // The capital may only come from the start of the sentence.
            let opening = ctx.previous.as_deref() == Some("") && word.chars().filter(|c| c.is_uppercase()).count() == 1;
            match self.habits.form(&key) {
                Some(f) if opening => f.to_string(),
                _ if opening => key,
                _ => word.replace('’', "'"),
            }
        };
        self.habits.learn(&form, &ctx.habits(), weight, today);
    }

    /// The user put back what they had typed: it is never fixed again.
    pub fn refuse(&mut self, typed: &str) {
        self.habits.refuse(typed);
    }

    /// The user chose another word instead: it may be fixed again.
    pub fn accept(&mut self, typed: &str) {
        self.habits.accept(typed);
    }

    /// Takes into account what was learnt.
    pub fn refresh(&mut self) {
        let p = self.personal_words();
        self.set_personal_words(p);
    }

    /// The long part of `refresh`, which changes nothing.
    pub fn personal_words(&self) -> PersonalWords {
        let score = |p: f32| (255.0 + 12.0 * p.ln()).round().clamp(1.0, 255.0) as u8;
        let total = self.habits.total().max(1.0);
        // The more was typed, the more the habits are trusted.
        let trust = 0.5 * total / (total + 300.0);
        let mut words: Vec<(String, u8)> = self
            .habits
            .words()
            .map(|(w, n)| {
                let own = trust * n / total;
                let s = match self.usual(&lower(w)) {
                    Some((_, usual)) => score(((1.0 - trust) * usual.exp() + own).clamp(usual.exp(), (usual + MOST_GAIN).exp())),
                    None => score(own).max(if self.composed(&lower(w)) { 100 } else { OWN_WORD }),
                };
                (w.to_string(), s)
            })
            .collect();
        words.extend(self.written.iter().map(|w| (w.clone(), OWN_WORD)));
        words.sort_by_cached_key(|(w, _)| lower(w));
        PersonalWords(Dict::from_words(&words))
    }

    pub fn set_personal_words(&mut self, words: PersonalWords) {
        self.personal = words.0;
    }

    /// A word of the dictionaries: its usual form, and the logarithm of its frequency.
    fn usual(&self, key: &str) -> Option<(&str, f32)> {
        self.dicts.iter().filter_map(|d| d.find(key).map(|i| (d.word(i), ln(d.score(i))))).max_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn touch(&self, a: char, b: char) -> bool {
        let at = |c: char| self.keys.iter().find(|k| k.0 == c);
        match (at(a), at(b)) {
            (Some(a), Some(b)) => (a.1 - b.1).abs() <= 1.05 && (a.2 - b.2).abs() <= 1.05,
            _ => false,
        }
    }

    fn all(&self) -> impl Iterator<Item = &Dict> {
        self.dicts.iter().chain([&self.personal])
    }

    /// Whether this is a word of one of the dictionaries.
    pub fn knows(&self, word: &str) -> bool {
        let key = lower(word);
        self.all().any(|d| d.find(&key).is_some()) || self.composed(&key)
    }

    fn composed(&self, key: &str) -> bool {
        // "l'ordinateur", "Marie's", "dis-moi": known if each part is.
        if let Some((a, b)) = key.split_once('\'') {
            if ELISIONS.contains(&a) && !b.is_empty() {
                return self.knows(b);
            }
            if b == "s" {
                return self.knows(a);
            }
        }
        key.contains('-') && key.split('-').all(|p| !p.is_empty() && self.knows(p))
    }

    /// How likely each language is, from the last words.
    fn languages(&self, recent: &[&str]) -> Vec<f32> {
        let mut q = vec![0.0f32; self.dicts.len()];
        for w in recent {
            let key = lower(w);
            let p: Vec<f32> = self.dicts.iter().map(|d| d.find(&key).map_or(-16.0, |i| ln(d.score(i)).max(-16.0))).collect();
            let top = p.iter().copied().fold(f32::MIN, f32::max);
            for (q, p) in q.iter_mut().zip(&p) {
                // One word says a lot, never everything: people mix languages.
                *q = (*q * 0.85) + (p - top).max(-2.0);
            }
        }
        let top = q.iter().copied().fold(f32::MIN, f32::max);
        q.iter().map(|x| (x - top).max(-4.0)).collect()
    }

    pub fn suggest(&self, before: &str) -> Suggestions {
        let before = before.char_indices().rev().nth(200).map_or(before, |(i, _)| &before[i..]);
        let Some(typed) = current(before) else { return Suggestions::default() };
        let ctx = context(&before[..before.len() - typed.len()]);
        let langs = self.languages(&ctx.recent);
        if typed.is_empty() {
            // A word just finished without a space: nothing to propose yet.
            let ready = before.is_empty() || before.ends_with(|c: char| c.is_whitespace());
            return Suggestions { words: if ready { self.next(&ctx, &langs) } else { Vec::new() }, ..Default::default() };
        }
        let key = lower(typed);
        let letters = key.chars().count();
        if key.starts_with(['\'', '-']) || letters > 32 {
            return Suggestions { typed: typed.into(), ..Default::default() };
        }

        let (found, literal) = self.found(&key, &ctx, &langs);
        let correction = self.correction(typed, &key, letters, &found, literal, &ctx);
        let mut words: Vec<String> = Vec::new();
        for c in correction.iter().chain(&found) {
            let w = cased(typed, &c.text);
            if w != typed && !words.contains(&w) {
                words.push(w);
            }
        }
        words.truncate(6);
        Suggestions { typed: typed.into(), words, correction: correction.map(|c| cased(typed, &c.text)) }
    }

    /// The words that may have been meant, the best first, and the score of the typed one.
    fn found(&self, key: &str, ctx: &Context, langs: &[f32]) -> (Vec<Candidate>, f32) {
        let mut found = self.candidates(key, Some(ctx), langs);
        // "l'ordi" is completed as "ordi".
        if let Some((a, b)) = key.split_once('\'')
            && ELISIONS.contains(&a)
            && !b.is_empty()
        {
            for mut c in self.candidates(b, None, langs) {
                c.text = format!("{a}'{}", c.text);
                // Less trusted than the elided words the dictionary has: "l'encore".
                c.score -= 2.5;
                c.whole -= 4.5;
                c.plain -= 4.5;
                found.push(c);
            }
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        let literal = found.iter().filter(|c| lower(&c.text) == key).map(|c| c.score).fold(f32::MIN, f32::max);
        // Once each, with the best of what each dictionary says.
        let mut once: Vec<Candidate> = Vec::with_capacity(found.len());
        for c in found {
            match once.iter_mut().find(|o| o.text == c.text) {
                Some(o) => {
                    o.whole = o.whole.max(c.whole);
                    o.plain = o.plain.max(c.plain);
                }
                None => once.push(c),
            }
        }
        (once, literal)
    }

    /// Reads a whole text: each of its words, and what to write instead of the
    /// wrong ones. Only what is very likely a typo is wrong: an unknown name, or
    /// a rare form, is left alone.
    pub fn check(&self, text: &str) -> Vec<Checked> {
        let mut out = Vec::new();
        let mut from = None;
        for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
            if is_word(c) {
                from.get_or_insert(i);
                continue;
            }
            let Some(start) = from.take() else { continue };
            let quotes = |c: char| matches!(c, '\'' | '’' | '-');
            let start = start + text[start..i].len() - text[start..i].trim_start_matches(quotes).len();
            let word = text[start..i].trim_end_matches(quotes);
            // Part of an address, a number or a file name.
            let glued = c.is_numeric() || matches!(c, '@' | '_' | '/' | '\\' | '=') || (c == '.' && text[i + 1..].starts_with(char::is_alphanumeric));
            if word.is_empty() || glued || current(&text[..start + word.len()]).is_none() {
                continue;
            }
            out.push(Checked {
                start: text[..start].encode_utf16().count() as u32,
                length: word.encode_utf16().count() as u32,
                instead: self.instead(&text[..start], word),
            });
        }
        out
    }

    /// What was meant instead of this word; nothing when it is right, or may be.
    fn instead(&self, before: &str, typed: &str) -> Vec<String> {
        let key = lower(typed);
        let letters = key.chars().count();
        let capitals = typed.chars().filter(|c| c.is_uppercase()).count();
        if !(3..=32).contains(&letters) || capitals > 1 || self.knows(typed) || self.habits.refuses(&key) {
            return Vec::new();
        }
        let before = before.char_indices().rev().nth(200).map_or(before, |(i, _)| &before[i..]);
        let ctx = context(before);
        let (mut found, literal) = self.found(&key, &ctx, &self.languages(&ctx.recent));
        found.retain(|c| c.whole > f32::MIN);
        found.sort_by(|a, b| b.whole.total_cmp(&a.whole));
        let sure = self.correction(typed, &key, letters, &found, literal, &ctx).is_some();
        // Two words equally likely: still a mistake, if each is close.
        let close = capitals == 0 && letters >= 4 && found.first().is_some_and(|b| {
            let near = lower(&b.text);
            b.cost <= 1.0 && b.whole > -(7.5 + 2.1 * letters.min(8) as f32) && !key.starts_with(&near) && !key.ends_with(&near)
        });
        if !sure && !close {
            return Vec::new();
        }
        let mut words: Vec<String> = Vec::new();
        for c in &found {
            let w = cased(typed, &c.text);
            if w != typed && !words.contains(&w) {
                words.push(w);
            }
        }
        words.truncate(5);
        words
    }

    /// The typo to fix on the next space, only when it is a sure one.
    fn correction(&self, typed: &str, key: &str, letters: usize, found: &[Candidate], literal: f32, ctx: &Context) -> Option<Candidate> {
        let capitals = typed.chars().filter(|c| c.is_uppercase()).count();
        if capitals > 1 || key.ends_with(['\'', '-']) {
            return None; // An acronym, a brand, or a word not finished.
        }
        if self.habits.refuses(key) {
            return None;
        }
        // "i" → "I", "france" → "France": the word itself, with its capital.
        if capitals == 0
            && let Some(c) = found.iter().find(|c| lower(&c.text) == key)
        {
            if c.text != key && c.score > -10.5 && !key.contains('\'') && found.iter().all(|o| o.whole <= c.score + 2.0) {
                return Some(c.clone());
            }
        }
        let mut others: Vec<&Candidate> = found.iter().filter(|c| c.whole > f32::MIN && lower(&c.text) != key).collect();
        others.sort_by(|a, b| b.whole.total_cmp(&a.whole));
        // "dams" in a French sentence: a word, but not one anybody means here.
        let stray = capitals == 0 && literal > f32::MIN && literal < -14.5 && others.first().is_some_and(|b| b.plain - literal > 6.0);
        if self.knows(typed) && !stray {
            let best = others.into_iter().find(|c| c.cost <= LIGHT)?;
            // A real word is only touched for its accents or its apostrophe
            // ("dont" in English), when the other is far more likely.
            // An accent typed on purpose ("dès") is never taken away.
            // The habits do not count: writing "où" often does not make "ou" a typo.
            let negation = best.text.ends_with("n't") && best.text.replace('\'', "") == key;
            let margin = if negation { 1.0 } else { 4.0 };
            let sure = letters >= 2 && key.is_ascii() && (negation || literal > f32::MIN) && best.plain - literal > margin;
            return sure.then(|| best.clone());
        }
        let (best, second) = (*others.first()?, others.get(1));
        // A name in the middle of a sentence is not a typo.
        if capitals == 1 && ctx.previous.as_deref() != Some("") && best.cost > LIGHT {
            return None;
        }
        // "achèterai", "constipée", "rappellerez": a form the dictionary lacks
        // more often than a letter too many.
        let near = lower(&best.text);
        if best.cost > 0.6 && (key.starts_with(&near) || key.ends_with(&near)) {
            return None;
        }
        // Against the chance that the user means a word nobody knows.
        let unknown = -(7.5 + 2.1 * letters.min(8) as f32);
        let clear = second.is_none_or(|s| best.whole - s.whole > 0.7 || s.cost - best.cost > 0.5);
        (best.whole > unknown && clear).then(|| best.clone())
    }

    /// The most likely words after the ones already there.
    fn next(&self, ctx: &Context, langs: &[f32]) -> Vec<String> {
        let Some(previous) = &ctx.previous else { return Vec::new() };
        let mut out: Vec<(f32, &str)> = Vec::new();
        let own = self.own_followers(ctx);
        for (d, q) in self.dicts.iter().zip(langs) {
            let first = if previous.is_empty() { Some(NONE) } else { d.find(previous) };
            for (w, s) in first.map_or(&[][..], |f| d.after(f)) {
                let w = d.word(*w);
                let mine = own.iter().find(|o| self.personal.word(o.0) == w).map_or(0.0, |o| o.1);
                out.push((((ln(*s) + q).exp() * 0.8 + mine).ln(), w));
            }
        }
        out.extend(own.iter().map(|(w, p)| (p.ln(), self.personal.word(*w))));
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut words: Vec<String> = Vec::new();
        for (_, w) in out {
            let w = if previous.is_empty() { capitalised(w) } else { w.to_string() };
            if !words.contains(&w) {
                words.push(w);
            }
            if words.len() == 3 {
                break;
            }
        }
        words
    }

    /// What the user writes after these words: the words (in `personal`) and how likely they are.
    fn own_followers(&self, ctx: &Context) -> Vec<(u32, f32)> {
        let mut out: Vec<(u32, f32)> = Vec::new();
        for before in ctx.habits() {
            for (w, p) in self.habits.after(&before) {
                let Some(w) = self.personal.find(w) else { continue };
                match out.iter_mut().find(|o| o.0 == w) {
                    Some(o) => o.1 = o.1.max(p),
                    None => out.push((w, p)),
                }
            }
        }
        out
    }

    fn candidates(&self, key: &str, ctx: Option<&Context>, langs: &[f32]) -> Vec<Candidate> {
        let previous = ctx.and_then(|c| c.previous.as_deref());
        let typed: Vec<char> = key.chars().collect();
        let mut out = Vec::new();
        for (d, q) in self.dicts.iter().zip(langs) {
            let pairs = match previous {
                Some("") => d.after(NONE),
                Some(p) => d.find(p).map_or(&[][..], |f| d.after(f)),
                None => &[],
            };
            Search { s: self, d, typed: &typed, limit: limit(typed.len()), pairs, found: Vec::new() }.run(*q, &mut out);
        }

        let own: Vec<(u32, u8)> = ctx.map_or(Vec::new(), |c| self.own_followers(c)).into_iter().map(|(w, p)| (w, (255.0 + 12.0 * p.ln()).round().clamp(1.0, 255.0) as u8)).collect();
        let from = out.len();
        Search { s: self, d: &self.personal, typed: &typed, limit: limit(typed.len()), pairs: &own, found: Vec::new() }.run(0.0, &mut out);
        for c in &mut out[from..] {
            let key = lower(&c.text);
            let Some((_, usual)) = self.usual(&key) else { continue };
            // A habit is worth what it adds to the word, in the language of the sentence.
            let here = self.dicts.iter().zip(langs).filter_map(|(d, q)| d.find(&key).map(|i| ln(d.score(i)) + q)).fold(f32::MIN, f32::max);
            c.score += here - usual;
            if c.whole > f32::MIN {
                c.whole += here - usual;
                c.plain = here - c.cost * MISTAKE;
            }
        }
        out
    }

    /// Cost of typing `t` for the letter `c` of the word.
    fn swap(&self, t: char, c: char) -> f32 {
        if t == c {
            0.0
        } else if t == fold(c) {
            0.12
        } else if fold(t) == fold(c) {
            0.4
        } else if self.touch(fold(t), fold(c)) {
            0.7
        } else {
            1.15
        }
    }
}

/// The words of the user, ready to be searched.
pub struct PersonalWords(Dict);

/// Mistakes allowed for a word of this length.
fn limit(letters: usize) -> f32 {
    match letters {
        0..=1 => 0.35,
        2 => 0.75,
        3 => 1.0,
        4..=5 => 1.45,
        6..=8 => 2.1,
        _ => 2.6,
    }
}

struct Search<'a> {
    s: &'a Suggester,
    d: &'a Dict,
    typed: &'a [char],
    limit: f32,
    pairs: &'a [(u32, u8)],
    /// (word, score, cost as a whole word, score as a whole word), the best first.
    found: Vec<(u32, f32, f32, f32)>,
}

/// One more letter of the word: the costs against each beginning of the typed text.
struct Step {
    row: Vec<f32>,
    ch: char,
    /// The best cost where the whole typed text was used, and the letters since.
    done: f32,
    more: u32,
}

impl Search<'_> {
    fn first(&self) -> Step {
        let mut row = vec![0.0f32];
        for i in 0..self.typed.len() {
            row.push(row[i] + self.extra(i));
        }
        Step { done: row[self.typed.len()], row, ch: '\0', more: 0 }
    }

    /// A letter typed for nothing.
    fn extra(&self, i: usize) -> f32 {
        match i.checked_sub(1).map(|p| (self.typed[p], self.typed[i])) {
            Some((a, b)) if a == b => 0.5,
            Some((a, b)) if self.s.touch(fold(a), fold(b)) => 0.75,
            _ => 1.0,
        }
    }

    fn step(&self, before: Option<&Step>, last: &Step, ch: char) -> Step {
        let missing = match ch {
            '\'' => 0.15,
            '-' => 0.3,
            c if c == last.ch => 0.45,
            _ => 0.95,
        };
        let mut row = Vec::with_capacity(last.row.len());
        row.push(last.row[0] + missing);
        for i in 0..self.typed.len() {
            let t = self.typed[i];
            let mut c = (last.row[i] + self.s.swap(t, ch)).min(last.row[i + 1] + missing).min(row[i] + self.extra(i));
            if let Some(b) = before
                && i > 0
                && t == fold(last.ch)
                && self.typed[i - 1] == fold(ch)
                && t != self.typed[i - 1]
            {
                c = c.min(b.row[i - 1] + 0.7);
            }
            row.push(c);
        }
        let end = row[self.typed.len()];
        // Typed in full here, or already before and the rest is to type.
        let (done, more) = if end <= last.done { (end, 0) } else { (last.done, last.more + 1) };
        Step { row, ch, done, more }
    }

    /// Records a word reached by `step`, typed in full or as a beginning.
    fn reached(&mut self, word: u32, step: &Step, ln_p: f32) {
        let end = step.row[self.typed.len()];
        let whole = if end <= self.limit { ln_p - end * MISTAKE } else { f32::MIN };
        // Few mistakes are guessed in a word that is not finished.
        let begun = step.more > 0 && step.done <= if self.typed.len() < 3 { 0.35 } else { self.limit.min(1.0) };
        let score = if begun { whole.max(ln_p - step.done * MISTAKE - step.more as f32 * TO_TYPE) } else { whole };
        if score == f32::MIN {
            return;
        }
        // Already there through the usual followers, with a better score.
        if let Some(old) = self.found.iter().position(|f| f.0 == word) {
            if self.found[old].1 >= score {
                return;
            }
            self.found.remove(old);
        }
        let at = self.found.partition_point(|f| f.1 > score);
        self.found.insert(at, (word, score, end, whole));
        self.found.truncate(KEEP);
    }

    fn walk(&mut self, node: u32, before: Option<&Step>, last: &Step) {
        let mut c = self.d.nodes[node as usize].child;
        while c != NONE {
            let n = &self.d.nodes[c as usize];
            let (next, word, best, ch) = (n.next, n.word, n.best, n.ch);
            let id = c;
            c = next;
            if best == 0 {
                continue;
            }
            let step = self.step(before, last, ch);
            let least = step.row.iter().copied().fold(step.done, f32::min);
            let floor = if self.found.len() == KEEP { self.found[KEEP - 1].1.max(HOPELESS) } else { HOPELESS };
            if least > self.limit || ln(best) - least * MISTAKE < floor {
                continue;
            }
            if word != NONE {
                let w = self.d.form(word);
                let s = self.d.score(w);
                if s > 0 {
                    self.reached(w, &step, ln(s));
                }
            }
            self.walk(id, Some(last), &step);
        }
    }

    fn run(mut self, language: f32, out: &mut Vec<Candidate>) {
        // The usual followers first: they set a high bar for the rest.
        for (w, s) in self.pairs {
            let (mut before, mut last) = (None, self.first());
            for ch in lower(self.d.word(*w)).chars() {
                let step = self.step(before.as_ref(), &last, ch);
                before = Some(std::mem::replace(&mut last, step));
            }
            let p = 0.5 * ln(self.d.score(*w)).exp() + 0.5 * ln(*s).exp();
            self.reached(*w, &last, p.ln());
        }
        let first = self.first();
        self.walk(0, None, &first);
        for (w, score, cost, whole) in self.found {
            let whole = if whole > f32::MIN { whole + language } else { whole };
            out.push(Candidate { text: self.d.word(w).to_string(), score: score + language, cost, whole, plain: whole });
        }
    }
}

fn capitalised(w: &str) -> String {
    let mut c = w.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// The word with the capitals of what was typed.
fn cased(typed: &str, word: &str) -> String {
    let letters: Vec<char> = typed.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
        word.to_uppercase()
    } else if letters.first().is_some_and(|c| c.is_uppercase()) {
        capitalised(word)
    } else {
        word.to_string()
    }
}
