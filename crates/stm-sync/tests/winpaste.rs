//! Files written by WinPaste itself (its own tests, with made-up data): if its
//! format changes, replace them and this test tells whether we still read it.

use stm_sync::clips::{Clips, Scope, join};

#[test]
fn reads_what_winpaste_writes() {
    let key = join(include_bytes!("data/winpaste/meta.json"), "phrase-secrete-test").unwrap();
    let files = [include_bytes!("data/winpaste/pc1.wps").to_vec(), include_bytes!("data/winpaste/pc2.wps").to_vec()];
    let clips = Clips::open(&key, &files, &[]).unwrap();
    let all = clips.list("", Scope::Pinned, 10);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].title.as_str(), all[0].text.as_str()), ("Mon titre", "contenu"));
}
