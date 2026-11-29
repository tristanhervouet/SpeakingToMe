//! Text metrics: word counts and word error rate (WER) against a reference.

/// Lowercased words, punctuation removed (apostrophes split words: "l'heure" -> "l", "heure").
pub fn normalize_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

/// Word-level edit distance between two texts.
pub fn word_edits(a: &str, b: &str) -> usize {
    let a = normalize_words(a);
    let b = normalize_words(b);
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Word error rate of `hypothesis` against `reference` (0.0 = perfect).
pub fn wer(reference: &str, hypothesis: &str) -> f64 {
    let n = normalize_words(reference).len();
    if n == 0 {
        return if normalize_words(hypothesis).is_empty() { 0.0 } else { 1.0 };
    }
    word_edits(reference, hypothesis) as f64 / n as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wer_basics() {
        assert_eq!(wer("Bonjour, le monde !", "bonjour le monde"), 0.0);
        assert!((wer("a b c d", "a x c") - 0.5).abs() < 1e-9);
        assert_eq!(word_edits("on se voit mardi", "on se voit lundi"), 1);
    }
}
