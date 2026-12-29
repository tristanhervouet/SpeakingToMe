//! Learns the names the user corrects by hand: a dictation wrote "Ervouet",
//! the user fixed it to "Hervouet" in the field; the next dictation finds the
//! fix and the name goes into the dictionary.

/// A word as compared: lowercase letters and digits only.
fn key(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn tokens(text: &str) -> Vec<&str> {
    text.split(|c: char| {
        c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | '(' | ')' | '"' | '«' | '»' | '“' | '”')
    })
    .map(|w| w.trim_matches(|c: char| c == '\'' || c == '’' || c == '-'))
    .filter(|w| !w.is_empty())
    .collect()
}

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut prev = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let cur = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(prev + usize::from(a[i - 1] != b[j - 1]));
            prev = cur;
        }
    }
    row[b.len()]
}

/// A name, a brand or a term: not a plain lowercase word, which the user may
/// have changed for any reason ("demain" → "jeudi").
fn looks_like_a_name(word: &str) -> bool {
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    letters >= 2 && word.chars().any(|c| c.is_uppercase() || c.is_ascii_digit())
}

/// The words the user corrected by hand in `pasted` (what the dictation wrote),
/// as the field now shows it (`field`, the text before the cursor). Only
/// spelling fixes of names are kept: the new spelling is close to the old one.
/// `known`: the dictionary's words, not learnt again.
pub fn corrected_names(pasted: &str, field: &str, known: &[String]) -> Vec<String> {
    let old = tokens(pasted);
    if old.len() < 2 || old.len() > 400 {
        return Vec::new();
    }
    // The end of the field, a little longer than the dictation (it may have grown).
    let all = tokens(field);
    let new = &all[all.len().saturating_sub(old.len() * 2 + 20)..];
    // Words in common (longest common subsequence), on the compared form.
    let (ok, nk): (Vec<String>, Vec<String>) =
        (old.iter().map(|w| key(w)).collect(), new.iter().map(|w| key(w)).collect());
    let (n, m) = (ok.len(), nk.len());
    let mut l = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            l[i][j] =
                if ok[i] == nk[j] && old[i] == new[j] { l[i + 1][j + 1] + 1 } else { l[i + 1][j].max(l[i][j + 1]) };
        }
    }
    // Still the same text: most of the dictation is there, word for word.
    if (l[0][0] as usize) * 10 < n * 6 {
        return Vec::new();
    }
    // Walk the alignment; a run of changed words between two kept ones is a hunk.
    let (mut i, mut j) = (0, 0);
    let mut started = false;
    let mut hunks: Vec<(Vec<&str>, Vec<&str>)> = Vec::new();
    let mut cur: (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    while i < n && j < m {
        if ok[i] == nk[j] && old[i] == new[j] {
            if started && (!cur.0.is_empty() || !cur.1.is_empty()) {
                hunks.push(std::mem::take(&mut cur));
            }
            cur = (Vec::new(), Vec::new());
            started = true;
            i += 1;
            j += 1;
        } else if l[i + 1][j] >= l[i][j + 1] {
            cur.0.push(old[i]);
            i += 1;
        } else {
            // Words of the field before the dictation are not changes.
            if started {
                cur.1.push(new[j]);
            }
            j += 1;
        }
    }
    // The last words of the dictation changed: as many words of the field after it.
    if started {
        cur.0.extend_from_slice(&old[i..]);
        let take = cur.0.len().min(2).saturating_sub(cur.1.len());
        cur.1.extend_from_slice(&new[j..(j + take).min(m)]);
        hunks.push(cur);
    }
    let mut learnt: Vec<String> = Vec::new();
    for (from, to) in hunks {
        if from.is_empty() || to.is_empty() || from.len() > 3 || to.len() > 2 {
            continue;
        }
        let (from_k, to_k) = (key(&from.concat()), key(&to.concat()));
        let to_word = to.join(" ");
        if !looks_like_a_name(&to_word) || to_k.is_empty() {
            continue;
        }
        // A spelling fix, not another word: close once written as one.
        let close = from_k == to_k || distance(&from_k, &to_k) <= (to_k.chars().count() / 3).max(2);
        // A case-only change counts only for names written oddly ("iPhone", "WinPaste").
        let case_only = from.join(" ").to_lowercase() == to_word.to_lowercase();
        let odd_case = to_word.chars().skip(1).any(|c| c.is_uppercase());
        if !close || (case_only && !odd_case) {
            continue;
        }
        if known.iter().chain(learnt.iter()).any(|k| k.eq_ignore_ascii_case(&to_word)) {
            continue;
        }
        learnt.push(to_word);
    }
    learnt.truncate(3);
    learnt
}

#[cfg(test)]
mod tests {
    use super::*;

    fn learn(pasted: &str, field: &str) -> Vec<String> {
        corrected_names(pasted, field, &[])
    }

    #[test]
    fn a_name_fixed_by_hand_is_learnt() {
        assert_eq!(
            learn(
                "Bonjour, je suis Tristan Ervouet et je vous écris.",
                "Bonjour, je suis Tristan Hervouet et je vous écris. "
            ),
            vec!["Hervouet"]
        );
        // Text was there before the dictation, and more was typed after.
        assert_eq!(
            learn("On utilise win paste pour ça.", "Salut Paul,\n\nOn utilise WinPaste pour ça. Et aussi"),
            vec!["WinPaste"]
        );
        assert_eq!(learn("Il a un iphone tout neuf.", "Il a un iPhone tout neuf."), vec!["iPhone"]);
        // The last word of the dictation.
        assert_eq!(learn("Cordialement, Tristan Ervouet", "Cordialement, Tristan Hervouet"), vec!["Hervouet"]);
        assert_eq!(
            learn("Rendez-vous avec Mme Lefevre jeudi.", "Rendez-vous avec Mme Lefèvre jeudi."),
            vec!["Lefèvre"]
        );
    }

    #[test]
    fn other_edits_are_not_learnt() {
        for (pasted, field) in [
            // Nothing changed.
            ("Bonjour Paul, à demain.", "Bonjour Paul, à demain."),
            // Another word, not a spelling fix.
            ("On se voit demain matin.", "On se voit jeudi matin."),
            ("On se voit avec Paul demain.", "On se voit avec Jacques demain."),
            // A capital at the start of a sentence.
            ("merci pour tout.", "Merci pour tout."),
            ("je vais à paris demain.", "je vais à Paris demain."),
            // A plain word fixed (grammar), not a name.
            ("Les enfant sont partis.", "Les enfants sont partis."),
            // The dictation is gone: another text.
            ("Bonjour Paul, à demain.", "Rien à voir avec ce qui a été dicté ici."),
            ("", "Hervouet"),
        ] {
            assert!(learn(pasted, field).is_empty(), "{pasted} → {field}: {:?}", learn(pasted, field));
        }
    }

    #[test]
    fn known_words_are_not_learnt_again() {
        let known = vec!["Hervouet".to_string()];
        assert!(
            corrected_names("Je suis Tristan Ervouet, bonjour.", "Je suis Tristan Hervouet, bonjour.", &known)
                .is_empty()
        );
    }
}
