import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, type DictationState } from "./api";
import { setLanguage, t } from "./i18n";

/** Pixels the mouse must travel before a press becomes a drag. */
const DRAG_THRESHOLD = 4;

/** The floating microphone button: click to dictate, drag to move. */
export default function Bubble() {
  const [state, setState] = useState<DictationState["state"]>("idle");
  const [level, setLevel] = useState(0);
  const press = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    document.body.classList.add("bubble-body");
    api.getSettings().then((s) => setLanguage(s.language)).catch(() => {});
    const a = listen<DictationState>("dictation-state", (e) => setState(e.payload.state));
    const b = listen<number>("mic-level", (e) => setLevel(e.payload));
    return () => {
      a.then((f) => f());
      b.then((f) => f());
    };
  }, []);

  function onMouseDown(e: React.MouseEvent) {
    if (e.button === 0) press.current = { x: e.screenX, y: e.screenY };
  }

  function onMouseMove(e: React.MouseEvent) {
    const p = press.current;
    if (p && Math.hypot(e.screenX - p.x, e.screenY - p.y) > DRAG_THRESHOLD) {
      press.current = null;
      getCurrentWindow().startDragging().catch(() => {});
    }
  }

  function onMouseUp() {
    if (press.current) {
      press.current = null;
      api.toggleDictation().catch(() => {});
    }
  }

  const recording = state === "listening" || state === "handsfree";
  const busy = state === "processing";
  const scale = 1 + Math.min(0.35, Math.sqrt(level) * 0.6);
  return (
    <div className="bubble-wrap">
      <button
        className={`bubble ${recording ? "rec" : ""} ${busy ? "busy" : ""}`}
        aria-label={t("bubble_tip")}
        onMouseDown={onMouseDown}
        onMouseMove={onMouseMove}
        onMouseUp={onMouseUp}
        onMouseLeave={() => (press.current = null)}
      >
        <span className="ring" style={{ transform: `scale(${recording ? scale : 1})` }} />
        {busy ? (
          <svg viewBox="0 0 24 24">
            <path d="M12 3a9 9 0 1 0 9 9" />
          </svg>
        ) : recording ? (
          <svg viewBox="0 0 24 24">
            <rect x="7" y="7" width="10" height="10" rx="2" fill="currentColor" />
          </svg>
        ) : (
          <svg viewBox="0 0 24 24">
            <rect x="9" y="3" width="6" height="11" rx="3" />
            <path d="M5 11a7 7 0 0 0 14 0M12 18v3" />
          </svg>
        )}
      </button>
    </div>
  );
}
