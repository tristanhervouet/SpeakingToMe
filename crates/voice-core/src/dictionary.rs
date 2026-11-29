//! User dictionary: terms whose spelling must be respected, and deterministic
//! replacements (`btw -> by the way`) applied after the rewrite.

use regex::RegexBuilder;

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Term(String),
    Replace { from: String, to: String },
}

#[derive(Debug, Clone, Default)]
pub struct Dictionary {
    pub entries: Vec<Entry>,
}

impl Dictionary {
    /// One entry per line; `#` starts a comment; `a -> b` is a replacement.
    pub fn parse(text: &str) -> Self {
        let entries = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| match l.split_once("->") {
                Some((from, to)) if !from.trim().is_empty() && !to.trim().is_empty() => {
                    Entry::Replace {
                        from: from.trim().to_string(),
                        to: to.trim().to_string(),
                    }
                }
                _ => Entry::Term(l.to_string()),
            })
            .collect();
        Self { entries }
    }

    /// Words the models should know how to spell (terms and replacement targets).
    pub fn vocabulary(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for e in &self.entries {
            let w = match e {
                Entry::Term(t) => t,
                Entry::Replace { to, .. } => to,
            };
            if !v.contains(w) {
                v.push(w.clone());
            }
        }
        v
    }

    /// Applies replacements on whole words, case-insensitively.
    /// Returns the new text and the number of replacements made.
    pub fn apply(&self, text: &str) -> (String, usize) {
        let mut out = text.to_string();
        let mut count = 0;
        for e in &self.entries {
            let Entry::Replace { from, to } = e else { continue };
            // Word boundaries that also work for terms like "C++".
            let pattern = format!(
                r"(^|[^\p{{L}}\p{{N}}_])({})($|[^\p{{L}}\p{{N}}_])",
                regex::escape(from)
            );
            let Ok(re) = RegexBuilder::new(&pattern).case_insensitive(true).build() else {
                continue;
            };
            let mut pos = 0;
            while let Some(range) = re.captures_at(&out, pos).map(|c| c.get(2).unwrap().range()) {
                pos = range.start + to.len();
                out.replace_range(range, to);
                count += 1;
            }
        }
        (out, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_replace() {
        let d = Dictionary::parse("# comment\nWinPaste\nbtw -> by the way\nC++ -> C plus plus\n");
        assert_eq!(d.entries.len(), 3);
        let (t, n) = d.apply("BTW I use C++, btw.");
        assert_eq!(t, "by the way I use C plus plus, by the way.");
        assert_eq!(n, 3);
        let (t, n) = d.apply("subtwo stays");
        assert_eq!((t.as_str(), n), ("subtwo stays", 0));
        assert_eq!(d.vocabulary(), vec!["WinPaste", "by the way", "C plus plus"]);
    }

    #[test]
    fn adjacent_matches() {
        let d = Dictionary::parse("btw -> by the way");
        assert_eq!(d.apply("btw btw").0, "by the way by the way");
    }
}
