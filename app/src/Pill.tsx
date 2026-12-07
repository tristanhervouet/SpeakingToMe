import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type DictationState, type Settings } from "./api";
import { errorText, setLanguage, t } from "./i18n";

const BARS = 9;
/** Bars further from the centre move less, like a voice waveform. */
const SHAPE = Array.from({ length: BARS }, (_, i) => 1 - Math.abs(i - (BARS - 1) / 2) / BARS);

/** The small recording indicator shown at the bottom of the screen. */
export default function Pill() {
  const [state, setState] = useState<DictationState>({ state: "idle", message: "" });
  const [level, setLevel] = useState(0);
  const tick = useRef(0);
  const [lang, setLang] = useState("auto");
  /** The microphone menu is open on the pill: it stays, even when idle. */
  const [held, setHeld] = useState(false);
  const pill = useRef<HTMLDivElement>(null);

  // Tell the app where the visible pill is, so it knows when the mouse rests on it.
  useEffect(() => {
    const el = pill.current;
    if (!el) return;
    const report = () => {
      const r = el.getBoundingClientRect();
      api.pillBox(r.left, r.top, r.width, r.height).catch(() => {});
    };
    const o = new ResizeObserver(report);
    o.observe(el);
    return () => o.disconnect();
  }, []);

  useEffect(() => {
    document.body.classList.add("pill-body");
    const apply = (s: Settings) => {
      setLanguage(s.language);
      setLang(s.dictation_language);
    };
    const refreshLanguage = () => api.getSettings().then(apply).catch(() => {});
    refreshLanguage();
    const d = listen<Settings>("settings-changed", (e) => apply(e.payload));
    const h = listen<boolean>("pill-held", (e) => setHeld(e.payload));
    const a = listen<DictationState>("dictation-state", (e) => {
      if (e.payload.state === "listening" || e.payload.state === "handsfree") refreshLanguage();
      setState(e.payload);
    });
    const b = listen<number>("mic-level", (e) => {
      tick.current += 1;
      setLevel(e.payload);
    });
    // Each show is pinged: answering tells the app this page is alive.
    const c = listen<number>("pill-ping", (e) => {
      api.pillAnswer(e.payload).catch(() => {});
    });
    // After a reload, pick up the dictation already under way.
    a.then(() => api.pillState())
      .then(setState)
      .catch(() => {});
    return () => {
      a.then((f) => f());
      b.then((f) => f());
      c.then((f) => f());
      d.then((f) => f());
      h.then((f) => f());
    };
  }, []);

  const loud = Math.min(1, Math.sqrt(level) * 1.6);
  const langChip = <span className="pill-lang">{lang === "auto" ? t("lang_auto_short") : lang.toUpperCase()}</span>;
  return (
    <div className={`pill-wrap ${state.state} ${held ? "held" : ""}`}>
      <div className="pill" ref={pill}>
        {state.state === "idle" && held && (
          <>
            <span className="pill-label">{t("pill_ready")}</span>
            {langChip}
          </>
        )}
        {(state.state === "listening" || state.state === "handsfree") && (
          <>
            <span className="rec-dot" />
            <div className="bars">
              {SHAPE.map((s, i) => {
                const wobble = 0.75 + 0.25 * Math.sin(tick.current * 0.9 + i * 1.7);
                const h = 4 + 22 * loud * s * wobble;
                return <span key={i} style={{ height: `${h}px` }} />;
              })}
            </div>
            <span className="pill-label">
              {state.state === "handsfree" ? t("handsfree") : t("listening")}
              {state.state === "handsfree" && <span className="pill-note"> · {t("esc_hint")}</span>}
              {state.message === "mic_fallback" && <span className="pill-note"> · {t("mic_fallback")}</span>}
              {state.message === "mic_lost" && <span className="pill-note"> · {t("mic_lost")}</span>}
            </span>
            {langChip}
          </>
        )}
        {(state.state === "processing" || state.state === "correcting") && (
          <>
            <div className="dots">
              <span />
              <span />
              <span />
            </div>
            <span className="pill-label">{t(state.state === "correcting" ? "correcting" : "processing")}</span>
          </>
        )}
        {state.state === "info" && <span className="pill-label">{errorText(state.message)}</span>}
        {state.state === "error" && <span className="pill-label err">{errorText(state.message)}</span>}
      </div>
    </div>
  );
}
