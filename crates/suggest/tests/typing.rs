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

fn type_all(e: &mut Suggester, text: &str, times: usize, day: u32) {
    for _ in 0..times {
        for (before, word) in words(text) {
            e.learn(before, word, 1.0, day);
        }
    }
    e.refresh();
}

/// Each word with the text before it.
fn words(s: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices().chain([(s.len(), ' ')]) {
        if c.is_alphabetic() || c == '\'' || c == '-' { start.get_or_insert(i); continue }
        if let Some(a) = start.take() { out.push((&s[..a], &s[a..i])) }
    }
    out
}

fn shown(e: &Suggester, before: &str) -> Vec<String> {
    e.suggest(before).words.into_iter().take(3).collect()
}

#[test]
fn learns_the_words_and_what_follows() {
    let mut e = engine();
    assert!(!shown(&e, "Je vous souhaite une excellente ").contains(&"semaine".into()));
    type_all(&mut e, "Je vous souhaite une excellente semaine. Le devis de Kaelig est prêt.", 3, 100);
    assert_eq!(shown(&e, "Je vous souhaite une excellente ")[0], "semaine");
    assert!(shown(&e, "On a le dev").contains(&"devis".into()));
    assert!(shown(&e, "avec Kae").contains(&"Kaelig".into()));
    assert!(shown(&e, "").contains(&"Je".into()));
    assert!(e.knows("kaelig"));
    // Once is an accident.
    type_all(&mut e, "Un zorglub.", 1, 100);
    assert!(!e.knows("zorglub"));
    type_all(&mut e, "Un zorglub.", 1, 101);
    assert!(e.knows("zorglub"));
}

#[test]
fn a_capital_at_the_start_is_not_kept() {
    let mut e = engine();
    type_all(&mut e, "Zorglub arrive. BONJOUR Marie.", 2, 1);
    assert!(shown(&e, "le zorgl").contains(&"zorglub".into()));
    assert!(shown(&e, "dire bonj").contains(&"bonjour".into()));
    type_all(&mut e, "Je vois Kaelig. Kaelig vient.", 2, 1);
    assert!(shown(&e, "et kael").contains(&"Kaelig".into()));
}

#[test]
fn a_correction_undone_is_not_done_again() {
    let mut e = engine();
    assert_eq!(fixes(&e, "tres").as_deref(), Some("très"));
    e.refuse("Tres");
    assert_eq!(fixes(&e, "tres"), None);
    let mut again = engine();
    again.load_habits(&e.save_habits(), 1);
    assert_eq!(fixes(&again, "tres"), None);
    e.accept("tres");
    assert_eq!(fixes(&e, "tres").as_deref(), Some("très"));
}

#[test]
fn habits_do_not_make_typos_of_real_words() {
    let mut e = engine();
    type_all(&mut e, "Je sais où il est. Là où tu es. Le côté où il va. Il a dû être là. I don't know. We can't.", 40, 1);
    for t in ["Tu veux du thé ou", "Il a", "Une cote", "Voici ce dont", "Je bois du", "Il prend la", "On est sur"] {
        assert_eq!(fixes(&e, t), fixes(&engine(), t), "{t}");
    }
}

#[test]
fn habits_are_kept_and_fade() {
    let mut e = engine();
    type_all(&mut e, "Je vous souhaite une excellente semaine avec Kaelig.", 5, 100);
    let mut later = engine();
    later.load_habits(&e.save_habits(), 110);
    assert_eq!(shown(&later, "une excellente ")[0], "semaine");
    later.load_habits(&e.save_habits(), 500);
    assert!(!shown(&later, "une excellente ").contains(&"semaine".into()));
    // A name is never forgotten: it would be fixed again.
    assert!(later.knows("Kaelig"));
    later.load_habits("w\tx\nn'importe quoi\na\t\t\tNaN\t3\nw\tkaelig\t-3\t2\t1", 3);
    assert!(!later.knows("Kaelig"));
}

/// Types the sentences in order, learning or not; gives the keys saved and the right words changed (%), on the second half.
fn lives(text: &[String], learn: bool) -> (f64, f64, f64, Duration) {
    let mut e = engine();
    let (mut keys, mut saved, mut count, mut wrong, mut next) = (0, 0, 0, 0, 0);
    let mut slow = Duration::ZERO;
    for (i, s) in text.iter().enumerate() {
        for (before, word) in words(s) {
            if i >= text.len() / 2 {
                let n = word.chars().count();
                keys += n;
                count += 1;
                for k in 0..n {
                    let t: String = word.chars().take(k).collect();
                    if shown(&e, &format!("{before}{t}")).iter().any(|w| w == word) { saved += n - k - 1; next += (k == 0) as usize; break }
                }
                wrong += e.suggest(&format!("{before}{word}")).correction.is_some() as usize;
            }
            if learn {
                let t = Instant::now();
                e.learn(before, word, 1.0, (i / 20) as u32);
                e.refresh();
                slow = slow.max(t.elapsed());
            }
        }
    }
    let pct = |a: usize, b: usize| 100.0 * a as f64 / b as f64;
    (pct(saved, keys), pct(next, count), pct(wrong, count), slow)
}

#[test]
fn measures_habits() {
    std::thread::scope(|t| {
        for l in ["fr", "en"] {
            t.spawn(move || {
                // Strangers' sentences, which share little; then someone who often repeats some of theirs.
                let all = sentences(l);
                let mut d = Dice(7);
                let usual: Vec<String> = (0..800).map(|i| if d.roll(3) == 0 { all[d.roll(1 + d.0 as usize % 40)].clone() } else { all[i % all.len()].clone() }).collect();
                for (name, text) in [("unrelated", &all), ("habits", &usual)] {
                    let (a, b) = (lives(text, false), lives(text, true));
                    println!("{l} {name}: keys saved {:.1} → {:.1} %, next word shown {:.1} → {:.1} %, right words changed {:.2} → {:.2} %, learning {:.1} ms at worst", a.0, b.0, a.1, b.1, a.2, b.2, b.3.as_secs_f64() * 1000.0);
                    // Nothing to gain from strangers, but next to nothing to lose either.
                    assert!(b.0 > a.0 + if name == "habits" { 5.0 } else { -0.5 }, "{l} {name}: learning does not help");
                    assert!(b.2 <= a.2 + 0.1, "{l} {name}: learning changes right words");
                }
            });
        }
    });
}

fn wrong(s: &Suggester, text: &str) -> Vec<(String, Vec<String>)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    s.check(text).into_iter().filter(|w| !w.instead.is_empty())
        .map(|w| (String::from_utf16(&units[w.start as usize..(w.start + w.length) as usize]).unwrap(), w.instead)).collect()
}

/// The spell checker: what is right is not underlined, in French, in English, or in both.
#[test]
fn spelling_leaves_right_words_alone() {
    let s = engine();
    for text in [
        "Est-ce que tu as besoin de mon aide ?",
        "Je n'arrive pas à me déconnecter, c'est trop compliqué et je dois sortir au jardin , je verrai ça plus tard",
        "Tu m’appelleras en visio avec la caméra et tu me montreras.",
        "Aujourd'hui, l'ordinateur de Camille est chez Ngozi. Dis-moi s'il redémarre.",
        "I don't know if we should meet tomorrow, it's Marie's birthday.",
        "On fait un meeting demain, I will send the link.",
        "Écrivez à camille.durandt@exemplle.com ou voir www.exemplle.fr/pagge et fichierr.txt, réf AB12cde",
        "La SNCF et l'URSSAF",
        "",
    ] {
        assert_eq!(wrong(&s, text), [], "{text}");
    }
    let (mut words, mut flagged) = (0, Vec::new());
    for t in sentences("fr").iter().chain(&sentences("en")) {
        words += s.check(t).len();
        flagged.extend(wrong(&s, t));
    }
    println!("right words underlined: {} of {words}: {flagged:?}", flagged.len());
    assert!(flagged.len() * 200 <= words);
}

#[test]
fn spelling_finds_typos() {
    let s = engine();
    for (text, word, meant) in [
        ("Tu as besion de moi", "besion", "besoin"),
        ("👍 Je suis en retart ce soir", "retart", "retard"),
        ("C'est vraiement bien", "vraiement", "vraiment"),
        ("I will recieve it", "recieve", "receive"),
        ("On se voit demian", "demian", "demain"),
    ] {
        let w = wrong(&s, text);
        assert!(w.len() == 1 && w[0].0 == word && w[0].1[0] == meant, "{text}: {w:?}");
    }
    let mut d = Dice(7);
    let (mut slips, mut seen, mut meant) = (0, 0, 0);
    for t in sentences("fr") {
        for w in t.split(' ').filter(|w| w.chars().count() > 4 && w.chars().all(char::is_lowercase)) {
            let typo = slip(w, &mut d);
            if s.knows(&typo) { continue }
            slips += 1;
            if let Some(f) = wrong(&s, &t.replacen(w, &typo, 1)).iter().find(|f| f.0 == typo) {
                seen += 1;
                meant += f.1.contains(&w.to_string()) as usize;
            }
        }
    }
    println!("typos: {slips}, underlined {seen}, the right word offered {meant}");
    assert!(seen * 10 >= slips * 8 && meant * 10 >= seen * 9);
}
