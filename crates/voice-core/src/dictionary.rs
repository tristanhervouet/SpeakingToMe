//! User dictionary: terms whose spelling must be respected, and deterministic
//! replacements (`btw -> by the way`) applied after the rewrite.

use regex::RegexBuilder;

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Term(String),
    Replace {
        from: String,
        to: String,
    },
    /// "ma signature", said alone, writes the text (several lines if needed).
    Snippet {
        trigger: String,
        text: String,
    },
}

#[derive(Debug, Clone, Default)]
pub struct Dictionary {
    pub entries: Vec<Entry>,
}

impl Dictionary {
    /// One entry per line; `#` starts a comment; `a -> b` is a replacement;
    /// `a => b` is a shortcut, `\n` in `b` being a line break.
    pub fn parse(text: &str) -> Self {
        let entries = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| match l.split_once("=>") {
                Some((trigger, text)) if !trigger.trim().is_empty() && !text.trim().is_empty() => {
                    Entry::Snippet { trigger: trigger.trim().to_string(), text: text.trim().replace("\\n", "\n") }
                }
                _ => Self::parse_line(l),
            })
            .collect();
        Self { entries }
    }

    /// The line of [`parse`] for an entry: `a -> b`, `a => b` or a term.
    pub fn line(entry: &Entry) -> String {
        match entry {
            Entry::Term(t) => t.clone(),
            Entry::Replace { from, to } => format!("{from} -> {to}"),
            Entry::Snippet { trigger, text } => format!("{trigger} => {}", text.replace('\n', "\\n")),
        }
    }

    fn parse_line(l: &str) -> Entry {
        match l.split_once("->") {
            Some((from, to)) if !from.trim().is_empty() && !to.trim().is_empty() => {
                Entry::Replace { from: from.trim().to_string(), to: to.trim().to_string() }
            }
            _ => Entry::Term(l.to_string()),
        }
    }

    /// Words the models should know how to spell (terms and replacement targets).
    pub fn vocabulary(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for e in &self.entries {
            let w = match e {
                Entry::Term(t) => t,
                Entry::Replace { to, .. } => to,
                Entry::Snippet { .. } => continue,
            };
            if !v.contains(w) {
                v.push(w.clone());
            }
        }
        v
    }

    /// The text of the shortcut a dictation is, when it is only that:
    /// "Ma signature.", "Insère ma signature", "insert my address".
    pub fn snippet(&self, raw: &str) -> Option<&str> {
        let said = crate::instructions::words(raw);
        let mut said = said.as_str();
        for lead in [
            "insere ", "inserer ", "insert ", "mets ", "met ", "colle ", "ajoute ", "tape ", "ecris ", "paste ",
            "add ", "type ",
        ] {
            said = said.strip_prefix(lead).unwrap_or(said);
        }
        self.entries.iter().find_map(|e| match e {
            Entry::Snippet { trigger, text } if !said.is_empty() && crate::instructions::words(trigger) == said => {
                Some(text.as_str())
            }
            _ => None,
        })
    }

    /// Applies replacements on whole words, case-insensitively.
    /// Returns the new text and the number of replacements made.
    pub fn apply(&self, text: &str) -> (String, usize) {
        let mut out = text.to_string();
        let mut count = 0;
        for e in &self.entries {
            let Entry::Replace { from, to } = e else {
                continue;
            };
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
    fn snippets_said_alone() {
        let mut d = Dictionary::parse("btw -> by the way");
        d.entries.push(Entry::Snippet { trigger: "ma signature".into(), text: "Tristan\n06 00 00 00 00".into() });
        d.entries.push(Entry::Snippet { trigger: "My address".into(), text: "1 rue de la Paix".into() });
        for said in ["Ma signature.", "ma signature", "Insère ma signature !", "Mets ma signature", "MA SIGNATURE"] {
            assert_eq!(d.snippet(said), Some("Tristan\n06 00 00 00 00"), "{said}");
        }
        assert_eq!(d.snippet("Insert my address."), Some("1 rue de la Paix"));
        for said in ["J'ai changé ma signature.", "Ma signature est en bas.", "", "Signature."] {
            assert_eq!(d.snippet(said), None, "{said}");
        }
        // Not a word the models must spell, and not a replacement inside a sentence.
        assert_eq!(d.vocabulary(), vec!["by the way"]);
        assert_eq!(d.apply("voici ma signature").0, "voici ma signature");
    }

    #[test]
    fn shortcuts_as_lines() {
        let d = Dictionary::parse("ma signature => Tristan\\nSpeaking To Me\nbtw -> by the way");
        assert_eq!(
            d.entries[0],
            Entry::Snippet { trigger: "ma signature".into(), text: "Tristan\nSpeaking To Me".into() }
        );
        assert_eq!(Dictionary::line(&d.entries[0]), "ma signature => Tristan\\nSpeaking To Me");
        assert_eq!(Dictionary::line(&d.entries[1]), "btw -> by the way");
        assert_eq!(Dictionary::parse(&Dictionary::line(&d.entries[0])).entries[0], d.entries[0]);
    }

    #[test]
    fn adjacent_matches() {
        let d = Dictionary::parse("btw -> by the way");
        assert_eq!(d.apply("btw btw").0, "by the way by the way");
    }
}
