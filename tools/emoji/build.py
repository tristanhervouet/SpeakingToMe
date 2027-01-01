"""Builds android/app/src/main/assets/emoji.txt, the names used to search the emojis.

    python tools/emoji/build.py <folder>

The folder holds emoji-test.txt (unicode.org/Public/emoji/latest) and, from
github.com/unicode-org/cldr-json, `annotations.json` of fr and en, saved as
a-fr.json, a-en.json (cldr-annotations-full) and d-fr.json, d-en.json
(cldr-annotations-derived-full). All under the Unicode License v3, kept beside
the result.

One emoji per line, in the order of Unicode: emoji, French name, French words,
English name, English words, separated by tabs.
"""
import json, pathlib, re, sys

src = pathlib.Path(sys.argv[1])
out = pathlib.Path(__file__).resolve().parents[2] / "android/app/src/main/assets/emoji.txt"


def names(lang):
    a = json.loads((src / f"a-{lang}.json").read_text("utf-8"))["annotations"]["annotations"]
    d = json.loads((src / f"d-{lang}.json").read_text("utf-8"))["annotationsDerived"]["annotations"]
    return {**d, **a}


all_names = [names("fr"), names("en")]
lines = []
for line in (src / "emoji-test.txt").read_text("utf-8").splitlines():
    m = re.match(r"([0-9A-F ]+?)\s*; fully-qualified\s*#", line)
    if not m:
        continue
    e = "".join(chr(int(c, 16)) for c in m.group(1).split())
    # The skin tones are chosen in the panel.
    if any(0x1F3FB <= ord(c) <= 0x1F3FF for c in e):
        continue
    cells = [e]
    for n in all_names:
        x = n.get(e) or n.get(e.replace("\ufe0f", ""))
        name = x["tts"][0] if x and x.get("tts") else ""
        words = [w for w in (x or {}).get("default", []) if w != name]
        cells += [name, ", ".join(words)]
    if cells[1] or cells[3]:
        lines.append("\t".join(c.replace("\t", " ") for c in cells))
out.write_text("\n".join(lines) + "\n", "utf-8", newline="\n")
print(len(lines), "emojis,", out.stat().st_size, "bytes")
