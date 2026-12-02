import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type DictationState } from "./api";
import { errorText, setLanguage, t } from "./i18n";

const BARS = 9;
/** Bars further from the centre move less, like a voice waveform. */
const SHAPE = Array.from({ length: BARS }, (_, i) => 1 - Math.abs(i - (BARS - 1) / 2) / BARS);

/** The small recording indicator shown at the bottom of the screen. */
export default function Pill() {
  const [state, setState] = useState<DictationState>({ state: "idle", message: "" });
  const [level, setLevel] = useState(0);
  const tick = useRef(0);

  useEffect(() => {
    document.body.classList.add("pill-body");
    const refreshLanguage = () => api.getSettings().then((s) => setLanguage(s.language)).catch(() => {});
    refreshLanguage();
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
    };
  }, []);

  const loud = Math.min(1, Math.sqrt(level) * 1.6);
  return (
    <div className={`pill-wrap ${state.state}`}>
      <div className="pill">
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
            </span>
          </>
        )}
        {state.state === "processing" && (
          <>
            <div className="dots">
              <span />
              <span />
              <span />
            </div>
            <span className="pill-label">{t("processing")}</span>
          </>
        )}
        {state.state === "error" && <span className="pill-label err">{errorText(state.message)}</span>}
      </div>
    </div>
  );
}
