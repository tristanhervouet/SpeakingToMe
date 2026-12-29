import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, applyTheme, type Settings } from "./api";
import { formatShortcut } from "./Activation";
import { setLanguage, t } from "./i18n";

/** One change, with a little of the text around it (see dictation.rs). */
interface ShownChange {
  before: string;
  old: string;
  new: string;
  after: string;
}

/** Changes listed before "and N more". */
const SHOWN = 6;

/** How long the names stay offered (WORDS_TIMEOUT in dictation.rs). */
const WORDS_MS = 10_000;

/** The bubble that shows a correction before it is applied. */
export default function Proposal() {
  const [changes, setChanges] = useState<ShownChange[]>([]);
  /** Names fixed by hand, offered for the dictionary. */
  const [words, setWords] = useState<string[]>([]);
  const [shortcut, setShortcut] = useState("");
  const card = useRef<HTMLDivElement>(null);

  useEffect(() => {
    document.body.classList.add("proposal-body");
    const apply = (s: Settings) => {
      setLanguage(s.language);
      applyTheme(s.appearance);
      setShortcut(s.correct_shortcut ? formatShortcut(s.correct_shortcut) : "");
    };
    api.getSettings().then(apply).catch(() => {});
    const a = listen<Settings>("settings-changed", (e) => apply(e.payload));
    const b = listen<ShownChange[]>("correction-proposal", (e) => {
      setWords([]);
      setChanges(e.payload);
    });
    const c = listen<string[]>("words-proposal", (e) => {
      setChanges([]);
      setWords(e.payload);
    });
    // Made-up correction for the demo page (dev server only, see demo.ts).
    if (import.meta.env.DEV && location.search.includes("demo") && location.search.includes("words")) {
      setWords(["Hervouet", "WinPaste"]);
    } else if (import.meta.env.DEV && location.search.includes("demo")) {
      setChanges([
        { before: "Les ", old: "chiffre", new: "chiffres", after: " du trimestre sont…" },
        { before: "…trimestre sont ", old: "meilleur", new: "meilleurs", after: " que prévu." },
        { before: "", old: "on ce voit", new: "On se voit", after: " mardi…" },
      ]);
    }
    return () => {
      a.then((f) => f());
      b.then((f) => f());
      c.then((f) => f());
    };
  }, []);

  // Once drawn, the app sizes the window to the card and shows it.
  useLayoutEffect(() => {
    if ((changes.length === 0 && words.length === 0) || !card.current) return;
    const h = Math.ceil(card.current.getBoundingClientRect().height) + 16;
    api.proposalReady(h).catch(() => {});
  }, [changes, words]);

  const answer = (apply: boolean) => {
    api.proposalAnswer(apply).catch(() => {});
    setChanges([]);
    setWords([]);
  };
  if (words.length > 0) {
    return (
      <div className="proposal-wrap">
        <div className="proposal words-offer" ref={card}>
          <div className="proposal-head">{t("words_offer")}</div>
          <div className="words-row">
            <div className="words-list">
              {words.map((w) => (
                <span key={w} className="word-chip">
                  {w}
                </span>
              ))}
            </div>
            <button className="icon-btn no" title={t("words_offer_no")} onClick={() => answer(false)}>
              ✕
            </button>
            <button className="icon-btn yes" title={t("words_offer_yes")} onClick={() => answer(true)}>
              ✓
            </button>
          </div>
          {/* Shrinks while the offer lasts: without an answer, nothing is added. */}
          <div className="words-timer" key={words.join("|")} style={{ animationDuration: `${WORDS_MS}ms` }}
            onAnimationEnd={() => answer(false)}
          />
        </div>
      </div>
    );
  }
  if (changes.length === 0) return null;
  const more = changes.length - SHOWN;
  return (
    <div className="proposal-wrap">
      <div className="proposal" ref={card}>
        <div className="proposal-head">
          {changes.length === 1 ? t("proposal_one") : t("proposal_many", { n: String(changes.length) })}
        </div>
        <ul className="proposal-list">
          {changes.slice(0, SHOWN).map((c, i) => (
            <li key={i}>
              <span className="ctx">{c.before}</span>
              {c.old && <del>{c.old}</del>}
              <ins>{c.new}</ins>
              <span className="ctx">{c.after}</span>
            </li>
          ))}
        </ul>
        {more > 0 && <div className="proposal-more">{t("proposal_more", { n: String(more) })}</div>}
        <div className="proposal-actions">
          <button className="ghost" onClick={() => answer(false)}>
            {t("proposal_quit")}
          </button>
          <button className="primary" onClick={() => answer(true)}>
            {t("proposal_apply")}
            {shortcut && <kbd className="small on-primary">{shortcut}</kbd>}
          </button>
        </div>
      </div>
    </div>
  );
}
