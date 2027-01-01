//! The engine on real sentences and simulated typos.
//! `cargo test -p suggest --release -- --nocapture` shows the figures.

use std::time::{Duration, Instant};
use suggest::Suggester;

const AZERTY: [&str; 3] = ["azertyuiop", "qsdfghjklm", "wxcvbn'"];

fn engine() -> Suggester {
    let dict = |l: &str| std::fs::read(format!("{}/../../android/app/src/main/assets/{l}.dict", env!("CARGO_MANIFEST_DIR"))).unwrap();
    Suggester::new(&[dict("fr"), dict("en")], &AZERTY.map(String::from))
}

fn sentences(l: &str) -> Vec<String> {
    std::fs::read_to_string(format!("{}/tests/data/{l}.txt", env!("CARGO_MANIFEST_DIR"))).unwrap()
        .lines().filter(|l| !l.starts_with('#')).map(String::from).collect()
}

/// A small generator, the same at each run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }
}

fn plain(c: char) -> char {
    "éèêëàâçùûîïôœ".chars().position(|x| x == c).map_or(c, |i| "eeeeaacuuiioo".chars().nth(i).unwrap())
}

/// One slip of the thumb: a neighbour, a letter left out, doubled or swapped.
fn slip(word: &str, d: &mut Dice) -> String {
    let mut w: Vec<char> = word.chars().collect();
    let i = 1 + d.roll(w.len() - 1);
    match d.roll(10) {
        0..=5 => {
            let c = plain(w[i].to_lowercase().next().unwrap());
            for (y, r) in AZERTY.iter().enumerate() {
                if let Some(x) = r.find(c) {
                    let mut near: Vec<char> = Vec::new();
                    for (yy, rr) in AZERTY.iter().enumerate() {
                        for (xx, cc) in rr.chars().enumerate() {
                            let left = |r: &str| (10 - r.len()) as f32 / 2.0;
                            let dx = (left(rr) + xx as f32 - left(r) - x as f32).abs();
                            if cc != c && cc != '\'' && dx <= 1.05 && yy.abs_diff(y) <= 1 { near.push(cc) }
                        }
                    }
                    w[i] = near[d.roll(near.len())];
                }
            }
        }
        6..=7 => { w.remove(i); }
        8 => w.insert(i, w[i]),
        _ => w.swap(i - 1, i),
    }
    w.into_iter().collect()
}

#[test]
fn measures_french() {
    measure("fr");
}

#[test]
fn measures_english() {
    measure("en");
}

fn measure(lang: &str) {
    let e = engine();
    {
        let mut d = Dice(42);
        let (mut words, mut wrong, mut examples) = (0, 0, Vec::new());
        let (mut typos, mut fixed, mut shown, mut harmed) = (0, 0, 0, 0);
        let (mut accents, mut accents_fixed) = (0, 0);
        let (mut time, mut worst, mut calls) = (Duration::ZERO, Duration::ZERO, 0);
        let (mut keys, mut saved) = (0, 0);
        for s in sentences(lang) {
            let mut start = None;
            for (i, c) in s.char_indices().chain([(s.len(), ' ')]) {
                if c.is_alphabetic() || c == '\'' || c == '-' { start.get_or_insert(i); continue }
                let Some(a) = start.take() else { continue };
                let (before, word) = (&s[..a], &s[a..i]);
                let mut ask = |t: &str| {
                    let t0 = Instant::now();
                    let r = e.suggest(&format!("{before}{t}"));
                    let dt = t0.elapsed();
                    time += dt; worst = worst.max(dt); calls += 1;
                    r
                };
                // Typed right: never touched.
                words += 1;
                if let Some(c) = ask(word).correction { wrong += 1; examples.push(format!("{word}→{c}")) }
                // Typed letter by letter until the word shows up.
                let n = word.chars().count();
                keys += n;
                for k in 0..n {
                    let t: String = word.chars().take(k).collect();
                    if ask(&t).words.iter().take(3).any(|w| w == word) { saved += n - k - 1; break }
                }
                if n >= 4 && word.chars().all(char::is_alphabetic) && word.chars().skip(1).all(char::is_lowercase) {
                    let t = slip(word, &mut d);
                    if t != word && !e.knows(&t) {
                        typos += 1;
                        let r = ask(&t);
                        if r.correction.as_deref() == Some(word) { fixed += 1 } else if r.correction.is_some() { harmed += 1 }
                        if r.words.iter().take(3).any(|w| w == word) { shown += 1 }
                    }
                }
                let bare: String = word.chars().map(plain).collect();
                if bare != word && !e.knows(&bare) {
                    accents += 1;
                    if ask(&bare).correction.as_deref() == Some(word) { accents_fixed += 1 }
                }
            }
        }
        let pct = |a: usize, b: usize| 100.0 * a as f64 / b.max(1) as f64;
        println!("{lang}: {words} words, touched wrongly {:.2} % | {typos} typos: fixed {:.0} %, fixed into another word {:.1} %, right word shown {:.0} % | accents {accents}: {:.0} % | keys saved {:.0} % | {:.2} ms mean, {:.1} ms worst",
            pct(wrong, words), pct(fixed, typos), pct(harmed, typos), pct(shown, typos), pct(accents_fixed, accents), pct(saved, keys),
            time.as_secs_f64() * 1000.0 / calls as f64, worst.as_secs_f64() * 1000.0);
        println!("   {}", examples.iter().take(25).cloned().collect::<Vec<_>>().join(", "));
        assert!(pct(wrong, words) < 1.0, "{lang}: right words are changed");
        assert!(pct(shown, typos) > 85.0, "{lang}: the right word is too often missing");
    }
}

fn fixes(e: &Suggester, before: &str) -> Option<String> {
    e.suggest(before).correction
}

#[test]
fn everyday_french() {
    let e = engine();
    for (typed, right) in [
        ("jai", "j'ai"), ("Jai", "J'ai"), ("cest", "c'est"), ("ca", "ça"), ("aujourdhui", "aujourd'hui"), ("quil", "qu'il"),
        ("tres", "très"), ("deja", "déjà"), ("etait", "était"), ("bonjpur", "bonjour"), ("Bonjoir", "Bonjour"),
        ("demzin", "demain"), ("rendez-vosu", "rendez-vous"), ("beaucuop", "beaucoup"), ("l'ecole", "l'école"), ("mercii", "merci"), ("Je vais te l'envoer", "l'envoyer"), ("Je reviens dams", "dans"),
    ] {
        assert_eq!(fixes(&e, typed).as_deref(), Some(right), "{typed}");
    }
    assert_eq!(fixes(&e, "Je pense que cest").as_deref(), Some("c'est"));
    assert_eq!(fixes(&e, "Bonsoir je sui").as_deref(), Some("suis"));
}

#[test]
fn everyday_english() {
    let e = engine();
    for (typed, right) in [
        ("I dont", "don't"), ("You can see that i", "I"), ("Yes, im", "I'm"), ("This is teh", "the"),
        ("Thank you very mucj", "much"), ("I will send you the documetn", "document"), ("We cant", "can't"),
    ] {
        assert_eq!(fixes(&e, typed).as_deref(), Some(right), "{typed}");
    }
}

#[test]
fn leaves_alone() {
    let e = engine();
    for typed in [
        "Voici ce dont", "dès", "sûr", "Je cherche dont", "Il a", "ou", "la", "Je travaille avec Hervouet", "sur Linguise", "WinPaste", "ABA", "tristan@exampl",
        "https://exampl", "www.exampl", "#tagg", "abc1defg", "Il me l'", "C'", "dis-moi", "l'ordinateur", "", " ", "?",
    ] {
        assert_eq!(fixes(&e, typed), None, "{typed}");
    }
}

#[test]
fn completes_and_predicts() {
    let e = engine();
    let has = |before: &str, word: &str| {
        let r = e.suggest(before);
        assert!(r.words.iter().take(3).any(|w| w == word), "{before}: {:?}", r.words);
    };
    has("Est-ce que tu peux m'envo", "m'envoyer");
    has("Bonj", "Bonjour");
    has("BONJ", "BONJOUR");
    has("à dem", "demain");
    has("See you tomor", "tomorrow");
    has("Je ne sais ", "pas");
    has("Thank ", "you");
    assert!(e.suggest("fini.").words.is_empty());
}

#[test]
fn personal_words() {
    let mut e = engine();
    assert_eq!(e.suggest("avec Hervo").words.iter().position(|w| w == "Hervouet"), None);
    e.set_personal(&["Hervouet".into(), "Speaking To Me".into(), "Linguise".into()]);
    assert!(e.suggest("avec Hervo").words.iter().take(3).any(|w| w == "Hervouet"));
    assert!(e.knows("linguise"));
    assert_eq!(fixes(&e, "avec linguise"), Some("Linguise".into()));
}

#[test]
fn a_damaged_file_is_left_out() {
    let mut e = Suggester::new(&[b"STMD1\xff\xff\xff\xff".to_vec(), Vec::new()], &[]);
    e.set_personal(&["essai".into()]);
    assert_eq!(e.suggest("ess").words, ["essai"]);
}
