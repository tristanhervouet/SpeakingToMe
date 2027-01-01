//! Lists the words of a text file that the spell checker would underline.
//! `cargo run --release -p suggest --example check -- file.txt`
fn main() {
    let dict = |l: &str| std::fs::read(format!("android/app/src/main/assets/{l}.dict")).unwrap();
    let s = suggest::Suggester::new(&[dict("fr"), dict("en")], &["azertyuiop", "qsdfghjklm", "wxcvbn'"].map(String::from));
    let text = std::fs::read_to_string(std::env::args().nth(1).expect("a file")).unwrap();
    let mut words = 0;
    for line in text.lines() {
        let units: Vec<u16> = line.encode_utf16().collect();
        for w in s.check(line) {
            words += 1;
            if !w.instead.is_empty() {
                println!("{} -> {:?}", String::from_utf16_lossy(&units[w.start as usize..(w.start + w.length) as usize]), w.instead);
            }
        }
    }
    println!("{words} words");
}
