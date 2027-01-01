"""Builds the keyboard's dictionaries (android/app/src/main/assets/*.dict).

    python tools/dict/build.py <folder with the downloads>

Sources, to download into that folder:
- fr.gz, en.gz: the word lists of Android's keyboard (Apache 2.0)
  https://android.googlesource.com/platform/packages/inputmethods/LatinIME/ dictionaries/{fr,en}_wordlist.combined.gz
- fra.bz2, eng.bz2: the sentences of Tatoeba (CC BY 2.0 FR, https://tatoeba.org)
  https://downloads.tatoeba.org/exports/per_language/fra/fra_sentences.tsv.bz2 (and eng)

The word lists come from written news; the sentences bring everyday language
and the pairs of words. One sentence in fifty is kept out, to measure on.

Format (little endian): "STMD1", u32 words, then for each word, sorted by its
lower case: u8 letters shared with the previous, u8 bytes that follow, bytes,
u8 score (255 + ln p * 12, 0: valid but never proposed). Then u32 first words;
for each: u32 word (0xFFFFFFFF: start of a sentence), u16 pairs, and for each
u32 word, u8 score of p(second | first).
"""
import bz2, collections, gzip, math, os, random, re, struct, sys

SRC = sys.argv[1]
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
WORD = re.compile(r"[^\W\d_]+(?:['-][^\W\d_]+)*")
# The characters of half the sentences of Tatoeba.
CAST = {"tom", "marie", "mary", "john", "boston", "tom's", "mary's"}
START = 0xFFFFFFFF

def score(p):
    return max(1, min(255, round(255 + math.log(p) * 12)))

def build(code, wordlist, sentences):
    old, valid = {}, set()
    for line in gzip.open(os.path.join(SRC, wordlist), "rt", encoding="utf-8"):
        if not line.startswith(" word="):
            continue
        d = dict(x.split("=", 1) for x in line.strip().split(",") if "=" in x)
        w, f = d["word"], int(d["f"])
        if len(w.encode()) > 60 or not WORD.fullmatch(w.replace(".", "")):
            continue
        if "offensive" in line:
            valid.add(w)
        elif f > 0:
            old[w] = 1.15 ** (f - 255)
    total = sum(old.values())
    lines = [l.split("\t")[2] for l in bz2.open(os.path.join(SRC, sentences), "rt", encoding="utf-8") if l.count("\t") >= 2]
    lines = [l.strip().replace("’", "'") for l in lines]
    random.Random(7).shuffle(lines)
    cut = len(lines) // 50
    held, train = lines[:cut], lines[cut:]

    lower = collections.defaultdict(list)
    for w in list(old) + list(valid):
        lower[w.lower()].append(w)
    known = set(old) | valid

    def form(w, first):
        """The dictionary's spelling: a capital at the start of a sentence says nothing."""
        if w in known and not first:
            return w
        forms = lower.get(w.lower())
        if not forms:
            return None
        return w.lower() if w.lower() in forms else (w if w in forms else forms[0])

    uni, pairs = collections.Counter(), collections.defaultdict(collections.Counter)
    for l in train:
        prev, first = START, True
        end = 0
        for m in WORD.finditer(l):
            if re.search(r"[.!?…:]", l[end:m.start()]):
                prev, first = START, True
            elif re.search(r"[,;()\"«»0-9]", l[end:m.start()]):
                prev = None
            w = form(m.group(), first)
            end, first = m.end(), False
            if w is None or w.lower() in CAST:
                prev = None
                continue
            uni[w] += 1
            if prev is not None:
                pairs[prev][w] += 1
            prev = w
    n = sum(uni.values())
    p = {w: 0.5 * old[w] / total + 0.5 * uni[w] / n for w in old}

    words = sorted(known, key=lambda w: (w.lower(), w))
    index = {w: i for i, w in enumerate(words)}
    out = bytearray(b"STMD1" + struct.pack("<I", len(words)))
    prev = ""
    for w in words:
        shared = len(os.path.commonprefix([prev, w]))
        rest = w[shared:].encode()
        out += struct.pack("BB", shared, len(rest)) + rest + bytes([score(p[w]) if w in p else 0])
        prev = w
    rows = []
    for a, followers in pairs.items():
        t = sum(followers.values())
        keep = [(b, c) for b, c in followers.most_common(60) if c >= 3 and b not in valid]
        if keep:
            rows.append((a if a == START else index[a], [(index[b], score(c / (t + 5))) for b, c in keep]))
    out += struct.pack("<I", len(rows))
    for a, keep in sorted(rows):
        out += struct.pack("<IH", a, len(keep))
        for b, s in sorted(keep):
            out += struct.pack("<IB", b, s)
    path = os.path.join(ROOT, "android", "app", "src", "main", "assets", code + ".dict")
    open(path, "wb").write(out)

    sample = [l for l in held if 20 <= len(l) <= 90 and not re.search(r"\d", l) and not (CAST & set(re.findall(r"\w+", l.lower())))][:600]
    with open(os.path.join(ROOT, "crates", "suggest", "tests", "data", code + ".txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("# Sentences of Tatoeba (https://tatoeba.org), CC BY 2.0 FR, kept out of the dictionary.\n" + "\n".join(sample) + "\n")
    print(code, len(words), "words,", len(valid), "never proposed,", sum(len(r[1]) for r in rows), "pairs,", len(out) // 1024, "KB,", len(sample), "test sentences")

build("fr", "fr.gz", "fra.bz2")
build("en", "en.gz", "eng.bz2")
