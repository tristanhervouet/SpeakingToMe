import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type Microphones, type Settings } from "./api";
import { SPOKEN, setLanguage, t } from "./i18n";

/**
 * The microphone menu, opened by resting the mouse on the pill or on the
 * floating button: pick another microphone (used at once, even during a
 * dictation) or the dictation language.
 */
export default function Menu() {
  const [mics, setMics] = useState<Microphones>({ devices: [], default: null });
  const [settings, setSettings] = useState<Settings | null>(null);
  const [inUse, setInUse] = useState<string | null>(null);
  const [opened, setOpened] = useState(0);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    document.body.classList.add("menu-body");
    const load = async () => {
      const [m, s, u] = await Promise.all([api.listMicrophones(), api.getSettings(), api.micInUse()]);
      setLanguage(s.language);
      setMics(m);
      setSettings(s);
      setInUse(u);
      setOpened((n) => n + 1);
    };
    const a = listen("menu-open", () => load().catch(() => {}));
    const b = listen<Settings>("settings-changed", (e) => setSettings(e.payload));
    // A dictation that starts or ends changes the microphone "in use".
    const c = listen("dictation-state", () => api.micInUse().then(setInUse).catch(() => {}));
    return () => {
      a.then((f) => f());
      b.then((f) => f());
      c.then((f) => f());
    };
  }, []);

  // Each opening, and each change of size: give the app our size, so it
  // places and shows the window.
  useLayoutEffect(() => {
    const el = box.current;
    if (!opened || !el) return;
    const report = () => {
      const r = el.getBoundingClientRect();
      api.menuSize(Math.ceil(r.width), Math.ceil(r.height)).catch(() => {});
    };
    report();
    const o = new ResizeObserver(report);
    o.observe(el);
    return () => o.disconnect();
  }, [opened]);

  if (!settings) return null;

  async function pickMic(name: string) {
    setSettings((s) => (s ? { ...s, microphone: name } : s));
    await api.selectMicrophone(name).catch(() => {});
    setInUse(await api.micInUse().catch(() => null));
  }

  async function pickLanguage(code: string) {
    if (!settings) return;
    const next = { ...settings, dictation_language: code };
    setSettings(next);
    await api.setSettings(next).catch(() => {});
  }

  const choices: [string, string][] = [
    ["", mics.default ? t("mic_auto", { name: mics.default }) : t("mic_auto_none")],
    ...mics.devices.map((d) => [d, d] as [string, string]),
  ];
  // Unplugged but still chosen: shown, so the choice stays visible.
  if (settings.microphone && !mics.devices.includes(settings.microphone)) {
    choices.push([settings.microphone, settings.microphone]);
  }
  // The quick-switch languages, as on the floating button.
  const languages = settings.favorite_languages.includes(settings.dictation_language)
    ? settings.favorite_languages
    : [settings.dictation_language, ...settings.favorite_languages];

  return (
    <div className="menu" ref={box}>
      <div className="menu-title">{t("menu_mic")}</div>
      {choices.map(([value, label]) => {
        const on = settings.microphone === value;
        const live = inUse !== null && (value ? inUse === value : !settings.microphone && inUse === mics.default);
        return (
          <button key={value || "default"} className={`menu-item ${on ? "on" : ""}`} onClick={() => pickMic(value)}>
            <span className="menu-check">{on ? "✓" : ""}</span>
            <span className="menu-name">{label}</span>
            {live && <span className="menu-live">{t("menu_in_use")}</span>}
          </button>
        );
      })}
      {languages.length > 1 && (
        <>
          <div className="menu-title">{t("menu_lang")}</div>
          <div className="menu-langs">
            {languages.map((code) => (
              <button
                key={code}
                className={`menu-lang ${settings.dictation_language === code ? "on" : ""}`}
                title={code === "auto" ? undefined : SPOKEN[code]}
                onClick={() => pickLanguage(code)}
              >
                {code === "auto" ? t("lang_auto_short") : code.toUpperCase()}
              </button>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
