//! A dictionary in memory: the words with their frequency, in a tree of
//! letters, and the pairs of words that often follow each other.
//! Built by tools/dict/build.py, which describes the format.

pub const NONE: u32 = u32::MAX;

pub struct Node {
    pub ch: char,
    pub child: u32,
    pub next: u32,
    /// The first word written with these letters (in any case), or NONE.
    pub word: u32,
    /// The best score at or below this node.
    pub best: u8,
}

#[derive(Default)]
pub struct Dict {
    text: String,
    starts: Vec<u32>,
    scores: Vec<u8>,
    pub nodes: Vec<Node>,
    /// (first word, start and end of its followers), sorted.
    firsts: Vec<(u32, u32, u32)>,
    followers: Vec<(u32, u8)>,
}

/// The score of the file back to the natural logarithm of a probability.
pub fn ln(score: u8) -> f32 {
    (score as f32 - 255.0) / 12.0
}

pub fn lower(s: &str) -> String {
    s.chars().map(|c| if c == '’' { '\'' } else { c }).flat_map(char::to_lowercase).collect()
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

impl Dict {
    /// `None` if the file is damaged.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let mut r = Reader(bytes);
        if r.take(5)? != b"STMD1" {
            return None;
        }
        let n = r.u32()?;
        let mut words = Vec::new();
        let mut word = String::new();
        for _ in 0..n {
            let (shared, len) = (r.u8()? as usize, r.u8()? as usize);
            let keep = word.char_indices().nth(shared).map_or(word.len(), |(i, _)| i);
            word.truncate(keep);
            word.push_str(std::str::from_utf8(r.take(len)?).ok()?);
            words.push((word.clone(), r.u8()?));
        }
        let mut d = Self::from_words(&words);
        for _ in 0..r.u32()? {
            let (first, count) = (r.u32()?, r.u16()?);
            let start = d.followers.len() as u32;
            for _ in 0..count {
                let (w, s) = (r.u32()?, r.u8()?);
                if w >= n {
                    return None;
                }
                d.followers.push((w, s));
            }
            d.firsts.push((first, start, d.followers.len() as u32));
        }
        Some(d)
    }

    /// Words sorted by their lower case go in faster, but any order works.
    pub fn from_words(words: &[(String, u8)]) -> Self {
        let mut d = Self { starts: vec![0], ..Self::default() };
        d.nodes.push(Node { ch: '\0', child: NONE, next: NONE, word: NONE, best: 0 });
        let mut path: Vec<(char, u32)> = Vec::new();
        for (word, score) in words {
            let index = d.scores.len() as u32;
            d.text.push_str(word);
            d.starts.push(d.text.len() as u32);
            d.scores.push(*score);
            let mut depth = 0;
            let mut node = 0;
            d.nodes[0].best = d.nodes[0].best.max(*score);
            let mut same = true;
            for c in lower(word).chars() {
                same = same && path.get(depth).is_some_and(|p| p.0 == c);
                node = if same { path[depth].1 } else { d.child(node, c) };
                if !same {
                    path.truncate(depth);
                    path.push((c, node));
                }
                depth += 1;
                let n = &mut d.nodes[node as usize];
                n.best = n.best.max(*score);
            }
            path.truncate(depth);
            let n = &mut d.nodes[node as usize];
            if n.word == NONE {
                n.word = index;
            }
        }
        d
    }

    fn child(&mut self, node: u32, ch: char) -> u32 {
        let mut last = NONE;
        let mut c = self.nodes[node as usize].child;
        while c != NONE {
            if self.nodes[c as usize].ch == ch {
                return c;
            }
            last = c;
            c = self.nodes[c as usize].next;
        }
        let new = self.nodes.len() as u32;
        self.nodes.push(Node { ch, child: NONE, next: NONE, word: NONE, best: 0 });
        if last == NONE {
            self.nodes[node as usize].child = new;
        } else {
            self.nodes[last as usize].next = new;
        }
        new
    }

    pub fn word(&self, i: u32) -> &str {
        &self.text[self.starts[i as usize] as usize..self.starts[i as usize + 1] as usize]
    }

    pub fn score(&self, i: u32) -> u8 {
        self.scores[i as usize]
    }

    /// The spellings that share these letters ("Rose", "rose"), the most frequent.
    pub fn form(&self, first: u32) -> u32 {
        let key = lower(self.word(first));
        let mut best = first;
        let mut i = first + 1;
        while (i as usize) < self.scores.len() && lower(self.word(i)) == key {
            if self.score(i) > self.score(best) {
                best = i;
            }
            i += 1;
        }
        best
    }

    /// A word whatever its capitals (`key` in lower case).
    pub fn find(&self, key: &str) -> Option<u32> {
        let mut node = 0u32;
        for ch in key.chars() {
            let mut c = self.nodes[node as usize].child;
            while c != NONE && self.nodes[c as usize].ch != ch {
                c = self.nodes[c as usize].next;
            }
            if c == NONE {
                return None;
            }
            node = c;
        }
        let w = self.nodes[node as usize].word;
        (w != NONE).then(|| self.form(w))
    }

    /// What often follows a word (NONE: the start of a sentence).
    pub fn after(&self, first: u32) -> &[(u32, u8)] {
        match self.firsts.binary_search_by_key(&first, |f| f.0) {
            Ok(i) => &self.followers[self.firsts[i].1 as usize..self.firsts[i].2 as usize],
            Err(_) => &[],
        }
    }
}
