//! What the user types most: their words, and the words they write one after
//! the other. Kept as counts, never as sentences; old habits fade away.

use crate::dict::lower;
use std::collections::HashMap;

/// A habit counts half as much after this many days.
const HALF_LIFE: f32 = 60.0;
/// Typed about twice: a habit, no longer an accident.
pub const ENOUGH: f32 = 1.5;
/// A few occurrences say little: this much of each count is put down to chance,
/// and this many unknown followers are added. Tuned with `measures_habits`.
const CHANCE: f32 = 1.3;
const DOUBT: f32 = 12.0;
const MOST_WORDS: usize = 3000;
const MOST_FOLLOWERS: usize = 8000;
const MOST_REFUSED: usize = 500;

#[derive(Clone, Copy, Default)]
struct Count {
    n: f32,
    day: u32,
}

impl Count {
    fn at(&self, today: u32) -> f32 {
        self.n * 0.5f32.powf(today.saturating_sub(self.day) as f32 / HALF_LIFE)
    }

    fn add(&mut self, weight: f32, today: u32) {
        *self = Self { n: (self.at(today) + weight).max(0.0), day: today };
    }
}

struct Word {
    form: String,
    count: Count,
    /// Typed often enough once: stays known, even long after.
    sure: bool,
}

#[derive(Default)]
pub struct Habits {
    today: u32,
    words: HashMap<String, Word>,
    /// By what comes before: "a" after one word, "a b" after two; "" is the start of a sentence.
    after: HashMap<String, HashMap<String, Count>>,
    followers: usize,
    /// Corrections undone by the user: these are never fixed again.
    refused: Vec<String>,
}

impl Habits {
    pub fn form(&self, key: &str) -> Option<&str> {
        self.words.get(key).map(|w| w.form.as_str())
    }

    /// The words to propose, with how often they are typed.
    pub fn words(&self) -> impl Iterator<Item = (&str, f32)> {
        self.words.values().map(|w| (w, w.count.at(self.today))).filter(|(w, n)| w.sure || *n >= ENOUGH).map(|(w, n)| (w.form.as_str(), n))
    }

    pub fn total(&self) -> f32 {
        self.words.values().map(|w| w.count.at(self.today)).sum()
    }

    pub fn learn(&mut self, form: &str, previous: &[String], weight: f32, today: u32) {
        self.today = self.today.max(today);
        let today = self.today;
        let key = lower(form);
        let w = self.words.entry(key.clone()).or_insert_with(|| Word { form: form.into(), count: Count::default(), sure: false });
        w.form = form.into();
        w.count.add(weight, today);
        w.sure |= w.count.n >= ENOUGH;
        if w.count.n <= 0.01 && weight < 0.0 {
            self.words.remove(&key);
        }
        for before in previous {
            let list = self.after.entry(before.clone()).or_default();
            let had = list.len();
            list.entry(key.clone()).or_default().add(weight, today);
            list.retain(|_, c| c.n > 0.01);
            self.followers = self.followers + list.len() - had;
        }
        self.trim();
    }

    /// What the user writes after these words: the word and how likely it is, by their habits alone.
    pub fn after(&self, before: &str) -> Vec<(&str, f32)> {
        let Some(list) = self.after.get(before) else { return Vec::new() };
        let all: f32 = list.values().map(|c| c.at(self.today)).sum();
        list.iter().map(|(w, c)| (w.as_str(), c.at(self.today))).filter(|(_, n)| *n >= ENOUGH).map(|(w, n)| (w, (n - CHANCE) / (all + DOUBT))).collect()
    }

    pub fn refuse(&mut self, typed: &str) {
        let key = lower(typed);
        self.refused.retain(|r| *r != key);
        self.refused.push(key);
        let extra = self.refused.len().saturating_sub(MOST_REFUSED);
        self.refused.drain(..extra);
    }

    pub fn accept(&mut self, typed: &str) {
        let key = lower(typed);
        self.refused.retain(|r| *r != key);
    }

    pub fn refuses(&self, key: &str) -> bool {
        self.refused.iter().any(|r| r == key)
    }

    /// The rarest and oldest go first when there are too many.
    fn trim(&mut self) {
        let today = self.today;
        let floor = |mut n: Vec<f32>, keep: usize| {
            n.sort_by(|a, b| b.total_cmp(a));
            n.get(keep).copied().unwrap_or(0.0)
        };
        if self.words.len() > MOST_WORDS {
            let least = floor(self.words.values().map(|w| w.count.at(today)).collect(), MOST_WORDS * 4 / 5);
            self.words.retain(|_, w| w.count.at(today) > least);
        }
        if self.followers > MOST_FOLLOWERS {
            let least = floor(self.after.values().flat_map(|l| l.values().map(|c| c.at(today))).collect(), MOST_FOLLOWERS * 4 / 5);
            self.after.retain(|_, l| {
                l.retain(|_, c| c.at(today) > least);
                !l.is_empty()
            });
            self.followers = self.after.values().map(HashMap::len).sum();
        }
    }

    /// One line per habit, to keep them from one day to the next.
    pub fn save(&self) -> String {
        let mut out = String::new();
        for w in self.words.values() {
            out += &format!("w\t{}\t{:.2}\t{}\t{}\n", w.form, w.count.n, w.count.day, w.sure as u8);
        }
        for (before, list) in &self.after {
            for (w, c) in list {
                out += &format!("a\t{before}\t{w}\t{:.2}\t{}\n", c.n, c.day);
            }
        }
        for r in &self.refused {
            out += &format!("r\t{r}\n");
        }
        out
    }

    /// The lines that cannot be read are left out.
    pub fn load(text: &str, today: u32) -> Self {
        let mut h = Self { today, ..Self::default() };
        let count = |n: &str, day: &str| Some(Count { n: n.parse().ok().filter(|n: &f32| n.is_finite() && *n >= 0.0)?, day: day.parse::<u32>().ok()?.min(today) });
        for line in text.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["w", form, n, day, sure] if !form.is_empty() => {
                    if let Some(count) = count(n, day) {
                        h.words.insert(lower(form), Word { form: form.into(), count, sure: sure == "1" });
                    }
                }
                ["a", before, word, n, day] => {
                    if let Some(c) = count(n, day) {
                        h.after.entry(before.into()).or_default().insert(word.into(), c);
                    }
                }
                ["r", typed] => h.refused.push(typed.into()),
                _ => {}
            }
        }
        h.followers = h.after.values().map(HashMap::len).sum();
        h
    }
}
