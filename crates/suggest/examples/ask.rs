//! cargo run -p suggest --release --example ask -- "We cant" "Je pense que cest"
fn main() {
    let dict = |l: &str| std::fs::read(format!("android/app/src/main/assets/{l}.dict")).expect("run from the repository");
    let e = suggest::Suggester::new(&[dict("fr"), dict("en")], &["azertyuiop", "qsdfghjklm", "wxcvbn'"].map(String::from));
    for a in std::env::args().skip(1) {
        println!("{a:?} → {:?}", e.suggest(&a));
    }
}
