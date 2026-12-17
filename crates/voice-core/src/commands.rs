//! Spoken formatting commands: "à la ligne", "virgule", "new paragraph"...
//!
//! The rewrite model reads them in any language (see [`RULE`]). The tables
//! here are the fallback when no model rewrites the text (raw level, no
//! rewrite engine), and they find a line break said at the very start or end
//! of a dictation, which the model's answer loses when it is trimmed.
//!
//! The tables are prudent: a word that is also an ordinary noun ("point",
//! "virgule", "deux points") is not converted after a determiner ("un point
//! important", "la virgule") or before a preposition ("deux points en fin de
//! match"). The model handles the cases the tables leave alone.

/// Instruction for the rewrite model.
pub const RULE: &str = "Spoken formatting commands: the speaker may dictate formatting in their own \
language, for example \"à la ligne\" / \"new line\" / \"nueva línea\" / \"neue Zeile\" (line break), \
\"nouveau paragraphe\" / \"new paragraph\" (blank line), \"virgule\" / \"comma\", \"point\" / \"period\" / \
\"full stop\", \"point d'interrogation\" / \"question mark\", \"point d'exclamation\" / \"exclamation mark\", \
\"deux points\" / \"colon\", \"point-virgule\" / \"semicolon\", \"points de suspension\" / \"ellipsis\", \
\"ouvrez les guillemets\" ... \"fermez les guillemets\" / \"open quote\" ... \"close quote\", \"ouvrez la \
parenthèse\" ... \"fermez la parenthèse\" / \"open parenthesis\" ... \"close parenthesis\", \"tiret\" / \
\"dash\" at the start of a line (a list item \"- \"). Replace each command with the symbol or the line \
break it stands for, never write the command words, and do not add a second punctuation mark where the \
speech-to-text engine already wrote one next to the command. A line break command gives exactly one line \
break, never a blank line: only a new paragraph command gives a blank line. Keep what is said between \
quotes exactly as spoken, without adding a colon before it or a period inside it. Use the typography of \
the language (in French, a space before : ? ! ; and « » quotes). Always start the word after a line break \
or an end of sentence with a capital letter, except list items, which follow the line before. Line breaks \
in the transcript were already dictated: keep them as they are. Convert only words meant as \
commands: in \"c'est un point important\", \"prends la ligne 6\", \"on a marqué deux points\", \"a new \
line of products\" the words are part of the sentence and stay as they are.";

/// How a command changes the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    /// A punctuation mark glued to the word before it.
    Mark(&'static str),
    /// A line break, or a blank line.
    Break(&'static str),
    /// An opening mark glued to the next word.
    Open(&'static str),
    /// A closing mark glued to the word before.
    Close(&'static str),
    /// A list item at the start of a line.
    Item,
}

/// Is the word a noun as well as a command: then it is only converted when
/// nothing shows it is used as a noun.
const AMBIGUOUS: bool = true;

type Entry = (&'static str, Act, bool);

const FR: &[Entry] = &[
    ("nouveau paragraphe", Act::Break("\n\n"), false),
    ("à la ligne", Act::Break("\n"), false),
    ("a la ligne", Act::Break("\n"), false),
    ("retour à la ligne", Act::Break("\n"), false),
    ("nouvelle ligne", Act::Break("\n"), false),
    ("point d'interrogation", Act::Mark("?"), false),
    ("point d'exclamation", Act::Mark("!"), false),
    ("points de suspension", Act::Mark("…"), false),
    ("point-virgule", Act::Mark(";"), false),
    ("point virgule", Act::Mark(";"), false),
    ("deux points", Act::Mark(":"), AMBIGUOUS),
    ("deux-points", Act::Mark(":"), false),
    ("virgule", Act::Mark(","), AMBIGUOUS),
    ("point final", Act::Mark("."), false),
    ("point", Act::Mark("."), AMBIGUOUS),
    ("ouvrez les guillemets", Act::Open("«"), false),
    ("ouvrir les guillemets", Act::Open("«"), false),
    ("ouvrez guillemets", Act::Open("«"), false),
    ("fermez les guillemets", Act::Close("»"), false),
    ("fermer les guillemets", Act::Close("»"), false),
    ("fermez guillemets", Act::Close("»"), false),
    ("ouvrez la parenthèse", Act::Open("("), false),
    ("ouvrir la parenthèse", Act::Open("("), false),
    ("ouvrez parenthèse", Act::Open("("), false),
    ("fermez la parenthèse", Act::Close(")"), false),
    ("fermer la parenthèse", Act::Close(")"), false),
    ("fermez parenthèse", Act::Close(")"), false),
    ("tiret", Act::Item, AMBIGUOUS),
];

const EN: &[Entry] = &[
    ("new paragraph", Act::Break("\n\n"), false),
    ("new line", Act::Break("\n"), AMBIGUOUS),
    ("next line", Act::Break("\n"), AMBIGUOUS),
    ("question mark", Act::Mark("?"), false),
    ("exclamation mark", Act::Mark("!"), false),
    ("exclamation point", Act::Mark("!"), false),
    ("semicolon", Act::Mark(";"), false),
    ("colon", Act::Mark(":"), AMBIGUOUS),
    ("comma", Act::Mark(","), AMBIGUOUS),
    ("full stop", Act::Mark("."), false),
    ("period", Act::Mark("."), AMBIGUOUS),
    ("ellipsis", Act::Mark("…"), AMBIGUOUS),
    ("open quote", Act::Open("\u{201c}"), false),
    ("close quote", Act::Close("\u{201d}"), false),
    ("end quote", Act::Close("\u{201d}"), false),
    ("open parenthesis", Act::Open("("), false),
    ("close parenthesis", Act::Close(")"), false),
    ("bullet point", Act::Item, false),
    ("dash", Act::Item, AMBIGUOUS),
];

const ES: &[Entry] = &[
    ("nuevo párrafo", Act::Break("\n\n"), false),
    ("nueva línea", Act::Break("\n"), AMBIGUOUS),
    ("punto y aparte", Act::Break(".\n"), false),
    ("punto y coma", Act::Mark(";"), false),
    ("signo de interrogación", Act::Mark("?"), false),
    ("signo de exclamación", Act::Mark("!"), false),
    ("dos puntos", Act::Mark(":"), AMBIGUOUS),
    ("coma", Act::Mark(","), AMBIGUOUS),
    ("punto final", Act::Mark("."), false),
    ("punto", Act::Mark("."), AMBIGUOUS),
    ("abrir paréntesis", Act::Open("("), false),
    ("cerrar paréntesis", Act::Close(")"), false),
    ("abrir comillas", Act::Open("«"), false),
    ("cerrar comillas", Act::Close("»"), false),
    ("guion", Act::Item, AMBIGUOUS),
];

const DE: &[Entry] = &[
    ("neuer absatz", Act::Break("\n\n"), false),
    ("neue zeile", Act::Break("\n"), AMBIGUOUS),
    ("fragezeichen", Act::Mark("?"), false),
    ("ausrufezeichen", Act::Mark("!"), false),
    ("semikolon", Act::Mark(";"), false),
    ("doppelpunkt", Act::Mark(":"), AMBIGUOUS),
    ("komma", Act::Mark(","), AMBIGUOUS),
    ("punkt", Act::Mark("."), AMBIGUOUS),
    ("klammer auf", Act::Open("("), false),
    ("klammer zu", Act::Close(")"), false),
    ("anführungszeichen unten", Act::Open("„"), false),
    ("anführungszeichen oben", Act::Close("\u{201c}"), false),
    ("spiegelstrich", Act::Item, false),
];

/// Words that show the next word is a noun ("un point", "the comma").
const DETERMINERS: &[&str] = &[
    "le", "la", "les", "l'", "un", "une", "des", "du", "de", "d'", "ce", "cet", "cette", "ces", "mon", "ma",
    "ton", "ta", "son", "sa", "notre", "votre", "leur", "nos", "vos", "leurs", "quel", "quelle", "chaque",
    "premier", "dernier", "même", "the", "a", "an", "this", "that", "my", "your", "his", "her", "our",
    "their", "each", "every", "el", "los", "las", "una", "uno", "este", "esta", "der", "die", "das", "ein",
    "eine", "einen", "einem", "dem", "den", "jeder", "zwei", "two", "deux", "dos",
];

/// Words that show the command words are part of the sentence when they
/// come right after ("deux points en fin de match", "new line of products").
const FOLLOWERS: &[&str] = &[
    "en", "de", "du", "des", "d'", "pour", "sur", "dans", "of", "for", "in", "on", "to", "and", "et", "is",
    "est", "sont", "are", "was", "important", "importante", "importants", "clé", "commun", "faible",
    "fort", "de", "del", "para", "con", "für", "von", "im", "mit",
];

fn table(language: Option<&str>) -> &'static [&'static [Entry]] {
    match language.map(|l| l.get(..2).unwrap_or(l).to_ascii_lowercase()).as_deref() {
        Some("fr") => &[FR],
        Some("en") => &[EN],
        Some("es") => &[ES],
        Some("de") => &[DE],
        // Unknown: the languages the tables know, most specific first.
        _ => &[FR, EN, ES, DE],
    }
}

/// A word of the text, lowercase, without the punctuation around it.
#[derive(Debug)]
struct Word<'a> {
    /// Lowercase, without surrounding punctuation.
    key: String,
    /// The word as written, with its punctuation.
    raw: &'a str,
}

fn words(text: &str) -> Vec<Word<'_>> {
    text.split_whitespace()
        .map(|raw| Word {
            key: raw
                .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’' && c != '-')
                .replace('’', "'")
                .to_lowercase(),
            raw,
        })
        .collect()
}

/// Splits "d'interrogation" so "point d'interrogation" matches word by word.
fn phrase_words(phrase: &str) -> Vec<&str> {
    phrase.split_whitespace().collect()
}

/// The command starting at word `i`, and how many words it takes.
/// The third value is true for a French command (French typography).
fn command_at(ws: &[Word], i: usize, tables: &[&[Entry]]) -> Option<(Act, usize, bool)> {
    let mut best: Option<(Act, usize, bool)> = None;
    for t in tables {
        for &(phrase, act, ambiguous) in t.iter() {
            let p = phrase_words(phrase);
            if i + p.len() > ws.len() || best.is_some_and(|(_, n, _)| n >= p.len()) {
                continue;
            }
            if !p.iter().enumerate().all(|(k, w)| ws[i + k].key == *w) {
                continue;
            }
            // Inside a phrase, a word with its own punctuation ("ligne,") ends it.
            if p.len() > 1 && ws[i..i + p.len() - 1].iter().any(|w| w.raw.ends_with([',', '.', ';', ':', '?', '!'])) {
                continue;
            }
            if ambiguous && is_noun_use(ws, i, p.len(), act) {
                continue;
            }
            best = Some((act, p.len(), std::ptr::eq(*t, FR)));
        }
    }
    best
}

fn is_noun_use(ws: &[Word], i: usize, len: usize, act: Act) -> bool {
    let before = i.checked_sub(1).map(|j| ws[j].key.as_str());
    // A determiner just before, unless the STT closed the previous phrase with a mark.
    let det = before.is_some_and(|b| DETERMINERS.contains(&b)) && !ws[i - 1].raw.ends_with([',', '.', ';', ':']);
    let after = ws.get(i + len);
    // A list item is followed by anything ("tiret du pain").
    let follower = act != Act::Item
        && after.is_some_and(|w| FOLLOWERS.contains(&w.key.as_str()))
        && !ws[i + len - 1].raw.ends_with([',', '.', ';', ':', '?', '!']);
    det || follower
}

/// Joins the pieces of the rewritten text with the right spaces.
struct Out {
    text: String,
    /// Next word starts a sentence.
    capital: bool,
    /// Glue the next word to what comes before (after an opening mark or a line break).
    glue: bool,
    french: bool,
}

impl Out {
    fn word(&mut self, w: &str) {
        if !self.text.is_empty() && !self.glue {
            self.text.push(' ');
        }
        if self.capital {
            let mut c = w.chars();
            if let Some(f) = c.next() {
                self.text.extend(f.to_uppercase());
                self.text.push_str(c.as_str());
            }
        } else {
            self.text.push_str(w);
        }
        self.capital = false;
        self.glue = false;
    }

    /// Removes a mark the STT already put where the command was said.
    fn drop_trailing_mark(&mut self) {
        let trimmed = self.text.trim_end_matches([',', '.', ';', ':', ' ', '\u{202f}']).len();
        if !self.text.ends_with('\n') {
            self.text.truncate(trimmed);
        }
    }

    fn mark(&mut self, m: &str) {
        self.drop_trailing_mark();
        if self.french && matches!(m, "?" | "!" | ":" | ";") && !self.text.is_empty() {
            self.text.push('\u{202f}');
        }
        self.text.push_str(m);
        self.capital = matches!(m, "." | "?" | "!" | "…");
        self.glue = false;
    }

    fn line_break(&mut self, b: &str) {
        // ".\n" from "punto y aparte".
        if let Some(rest) = b.strip_prefix('.') {
            self.mark(".");
            return self.line_break(rest);
        }
        self.text.truncate(self.text.trim_end_matches([' ', '\u{202f}']).len());
        self.text.push_str(b);
        self.capital = true;
        self.glue = true;
    }

    fn open(&mut self, m: &str) {
        if !self.text.is_empty() && !self.glue {
            self.text.push(' ');
        }
        self.text.push_str(m);
        if self.french && m == "«" {
            self.text.push('\u{a0}');
        }
        self.glue = true;
    }

    fn close(&mut self, m: &str) {
        self.drop_trailing_mark();
        if self.french && m == "»" {
            self.text.push('\u{a0}');
        }
        self.text.push_str(m);
        self.glue = false;
    }

    fn item(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.truncate(self.text.trim_end().len());
            self.text.push('\n');
        }
        self.text.push_str("- ");
        self.capital = false;
        self.glue = true;
    }
}

/// Applies the spoken commands to a transcript. `language` is an ISO 639-1
/// code, or `None` when unknown.
pub fn apply(text: &str, language: Option<&str>) -> String {
    let tables = table(language);
    let ws = words(text);
    let mut out = Out { text: String::new(), capital: false, glue: false, french: false };
    let mut i = 0;
    let mut changed = false;
    while i < ws.len() {
        match command_at(&ws, i, tables) {
            Some((act, n, french)) if !(matches!(act, Act::Item) && !at_line_start(&out, &ws, i)) => {
                changed = true;
                out.french = french;
                match act {
                    Act::Mark(m) => out.mark(m),
                    Act::Break(b) => out.line_break(b),
                    Act::Open(m) => out.open(m),
                    Act::Close(m) => out.close(m),
                    Act::Item => out.item(),
                }
                // After a closing mark, the punctuation the STT wrote is kept ("»,").
                let last = ws[i + n - 1].raw;
                if matches!(act, Act::Close(_)) && last.ends_with([',', '.']) {
                    out.text.push_str(&last[last.len() - 1..]);
                    out.capital = last.ends_with('.');
                }
                i += n;
            }
            _ => {
                out.word(ws[i].raw);
                i += 1;
            }
        }
    }
    if !changed {
        return text.to_string();
    }
    out.text.trim_end_matches(' ').to_string()
}

fn at_line_start(out: &Out, ws: &[Word], i: usize) -> bool {
    out.text.is_empty() || out.text.ends_with('\n') || i == 0 || ws[i - 1].raw.ends_with(':')
}

/// The model's answer, with the line breaks the speaker dictated: models
/// tend to put a blank line after a greeting even when a single line break
/// was asked for. `input` is the transcript sent to the model, with the
/// commands already applied; only when it has line breaks and no blank line
/// are the model's blank lines brought back to single breaks.
pub fn keep_breaks(input: &str, output: &str) -> String {
    if !input.contains('\n') || input.contains("\n\n") || !output.contains("\n\n") {
        return output.to_string();
    }
    let mut out = String::with_capacity(output.len());
    for c in output.chars() {
        if c == '\n' && out.ends_with('\n') {
            continue;
        }
        out.push(c);
    }
    out
}

/// A line break said at the start or the end of the dictation: the rewrite
/// model's answer is trimmed, so it is added back around it.
pub fn edge_breaks(raw: &str, language: Option<&str>) -> (&'static str, &'static str) {
    let tables = table(language);
    let ws = words(raw);
    let lead = match command_at(&ws, 0, tables) {
        Some((Act::Break(b), _, _)) => b,
        _ => "",
    };
    let mut trail = "";
    for start in (0..ws.len()).rev().take(3) {
        if let Some((Act::Break(b), n, _)) = command_at(&ws, start, tables)
            && start + n == ws.len()
            && start > 0
        {
            trail = b.trim_start_matches('.');
            break;
        }
    }
    (lead, trail)
}

/// A dictation that is only an action, said on its own: "efface ça" takes back
/// the last dictation, "envoie" sends the message. Said within a sentence, the
/// words are text ("je t'envoie le fichier"), so only the whole dictation counts.
pub fn action(raw: &str) -> Option<&'static str> {
    const UNDO: &[&str] = &[
        "efface ca", "efface", "effacer", "efface ca stp", "annule", "annuler", "annule ca", "supprime ca",
        "undo", "delete that", "scratch that", "erase that",
        "borra eso", "deshacer", "losch das", "rückgängig", "cancella", "annulla",
    ];
    const SEND: &[&str] = &[
        "envoie", "envoyer", "envoie le", "envoie ca", "envoie le message", "envoyer le message",
        "send", "send it", "send message", "send the message",
        "envia", "enviar", "senden", "abschicken", "invia",
    ];
    const CORRECT: &[&str] = &[
        "corrige", "corriger", "corrige ca", "corrige le texte", "corrige la phrase", "corrige les fautes",
        "correct", "correct that", "correct this", "proofread", "fix that", "fix the spelling",
        "corrige eso", "corregir", "korrigieren", "korrigiere das", "correggi",
    ];
    let said: String = raw
        .to_lowercase()
        .replace(['ç'], "c")
        .replace(['ö'], "o")
        .replace(['í'], "i")
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' })
        .collect();
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    if UNDO.contains(&said.as_str()) {
        Some("undo")
    } else if SEND.contains(&said.as_str()) {
        Some("send")
    } else if CORRECT.contains(&said.as_str()) {
        Some("correct")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_said_alone() {
        assert_eq!(action("Efface ça."), Some("undo"));
        assert_eq!(action("efface-ça !"), Some("undo"));
        assert_eq!(action("Scratch that."), Some("undo"));
        assert_eq!(action("Envoie."), Some("send"));
        assert_eq!(action("Envoie le message"), Some("send"));
        assert_eq!(action("Send it."), Some("send"));
        assert_eq!(action("Je t'envoie le fichier."), None);
        assert_eq!(action("Efface ça et recommence."), None);
        assert_eq!(action("Corrige ça."), Some("correct"));
        assert_eq!(action("Corrige les fautes de Paul."), None);
        assert_eq!(action(""), None);
    }

    fn fr(t: &str) -> String {
        apply(t, Some("fr"))
    }

    #[test]
    fn french_commands() {
        assert_eq!(fr("Bonjour Marc, à la ligne, je te confirme le rendez-vous."), "Bonjour Marc,\nJe te confirme le rendez-vous.");
        assert_eq!(
            fr("Bonjour virgule merci pour le fichier point je te rappelle demain point"),
            "Bonjour, merci pour le fichier. Je te rappelle demain."
        );
        assert_eq!(fr("Tu viens demain point d'interrogation"), "Tu viens demain\u{202f}?");
        assert_eq!(fr("Bonjour Marc. Nouveau paragraphe. Merci."), "Bonjour Marc.\n\nMerci.");
        assert_eq!(fr("Le budget ouvrez la parenthèse hors taxes fermez la parenthèse est validé."), "Le budget (hors taxes) est validé.");
        assert_eq!(
            fr("Il m'a dit ouvrez les guillemets on verra fermez les guillemets et il est parti."),
            "Il m'a dit «\u{a0}on verra\u{a0}» et il est parti."
        );
        assert_eq!(
            fr("Il faut acheter deux points à la ligne tiret du pain à la ligne tiret du lait"),
            "Il faut acheter\u{202f}:\n- du pain\n- du lait"
        );
        // The STT already wrote the mark next to the command.
        assert_eq!(
            fr("Bonjour Marc, virgule, merci pour ton retour. Point. À la ligne. Je regarde ça demain."),
            "Bonjour Marc, merci pour ton retour.\nJe regarde ça demain."
        );
    }

    #[test]
    fn ordinary_words_stay() {
        for t in [
            "C'est un point important pour la réunion.",
            "Prends la ligne 6 jusqu'à Nation.",
            "L'équipe a marqué deux points en fin de match.",
            "En maths, on place la virgule après les unités.",
            "Le tiret du six.",
        ] {
            assert_eq!(fr(t), t);
        }
        let en = |t: &str| apply(t, Some("en"));
        assert_eq!(en("We are launching a new line of products next month."), "We are launching a new line of products next month.");
        assert_eq!(en("The period of the contract is one year."), "The period of the contract is one year.");
    }

    #[test]
    fn other_languages() {
        assert_eq!(apply("Hi Sarah comma new line thanks for the update period", Some("en")), "Hi Sarah,\nThanks for the update.");
        assert_eq!(apply("Can you send it today question mark", Some("en")), "Can you send it today?");
        assert_eq!(apply("Hola Ana coma nueva línea gracias por todo punto", Some("es")), "Hola Ana,\nGracias por todo.");
        assert_eq!(apply("Hallo Thomas Komma neue Zeile danke für die Nachricht Punkt", Some("de")), "Hallo Thomas,\nDanke für die Nachricht.");
        // Language unknown: every table.
        assert_eq!(apply("Bonjour virgule à la ligne merci", None), "Bonjour,\nMerci");
    }

    #[test]
    fn dictated_breaks_are_kept() {
        assert_eq!(keep_breaks("Bonjour Marc,\nJe confirme.", "Bonjour Marc,\n\nJe confirme."), "Bonjour Marc,\nJe confirme.");
        // A new paragraph was dictated, or no break at all: the model's layout stays.
        assert_eq!(keep_breaks("Bonjour.\n\nMerci.\nÀ demain.", "Bonjour.\n\nMerci.\n\nÀ demain."), "Bonjour.\n\nMerci.\n\nÀ demain.");
        assert_eq!(keep_breaks("Bonjour Marc, je confirme.", "Bonjour Marc,\n\nJe confirme."), "Bonjour Marc,\n\nJe confirme.");
    }

    #[test]
    fn breaks_at_the_edges() {
        assert_eq!(edge_breaks("À la ligne. Merci pour tout.", Some("fr")), ("\n", ""));
        assert_eq!(edge_breaks("Merci pour tout, nouveau paragraphe.", Some("fr")), ("", "\n\n"));
        assert_eq!(edge_breaks("Prends la ligne", Some("fr")), ("", ""));
        assert_eq!(edge_breaks("Merci", None), ("", ""));
    }
}
