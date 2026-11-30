import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  applyTheme,
  type AppInfo,
  type DictationResult,
  type KeyStatus,
  type Settings,
} from "./api";
import { KeyField, MicPicker, TryBox } from "./components";
import { SPOKEN, errorText, setLanguage, t, type Key } from "./i18n";

type Page = "home" | "settings";

interface Entry extends DictationResult {
  at: Date;
}

export default function App() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [keys, setKeys] = useState<KeyStatus>({ mistral: false, gemini: false });
  const [page, setPage] = useState<Page>("home");
  const [entries, setEntries] = useState<Entry[]>([]);
  const [, rerender] = useState(0);

  const refreshKeys = useCallback(() => api.keyStatus().then(setKeys).catch(() => {}), []);

  useEffect(() => {
    api.getSettings().then((s) => {
      setLanguage(s.language);
      applyTheme(s.appearance);
      setSettings(s);
      // Asked once the app state is ready (see getSettings).
      refreshKeys();
    });
    const un = listen<DictationResult>("dictation-result", (e) =>
      setEntries((list) => [{ ...e.payload, at: new Date() }, ...list].slice(0, 50)),
    );
    return () => {
      un.then((f) => f());
    };
  }, [refreshKeys]);

  const save = useCallback(async (next: Settings) => {
    setSettings(next);
    setLanguage(next.language);
    applyTheme(next.appearance);
    rerender((n) => n + 1);
    const stored = await api.setSettings(next);
    setSettings(stored);
    return stored;
  }, []);

  if (!settings) return <div className="shell" />;

  const triggerLabel = t(`key_${settings.trigger}` as Key);

  if (!settings.onboarded) {
    return (
      <div className="shell">
        <Onboarding
          settings={settings}
          keys={keys}
          refreshKeys={refreshKeys}
          save={save}
          triggerLabel={triggerLabel}
        />
      </div>
    );
  }

  return (
    <div className="shell layout">
      <aside className="sidebar">
        <div className="brand">
          <img src="/icon.svg" alt="" />
          <span>{t("app_name")}</span>
        </div>
        <nav>
          <button className={page === "home" ? "on" : ""} onClick={() => setPage("home")}>
            {t("nav_home")}
          </button>
          <button className={page === "settings" ? "on" : ""} onClick={() => setPage("settings")}>
            {t("nav_settings")}
          </button>
        </nav>
        <div className="soon">{t("soon")}</div>
      </aside>
      <main className="content">
        {page === "home" ? (
          <Home
            keys={keys}
            entries={entries}
            triggerLabel={triggerLabel}
            handsFree={settings.hands_free}
            openSettings={() => setPage("settings")}
          />
        ) : (
          <SettingsPage settings={settings} keys={keys} refreshKeys={refreshKeys} save={save} />
        )}
      </main>
    </div>
  );
}

function Home({
  keys,
  entries,
  triggerLabel,
  handsFree,
  openSettings,
}: {
  keys: KeyStatus;
  entries: Entry[];
  triggerLabel: string;
  handsFree: boolean;
  openSettings: () => void;
}) {
  const ready = keys.mistral || keys.gemini;
  return (
    <div className="page">
      {ready ? (
        <section className="card hero">
          <div className="hero-icon">🎙</div>
          <div>
            <h1>{t("ready_title")}</h1>
            <p>{t("ready_text", { key: triggerLabel })}</p>
            {handsFree && <p className="muted">{t("ready_handsfree", { key: triggerLabel })}</p>}
          </div>
        </section>
      ) : (
        <section className="card hero warn">
          <div className="hero-icon">🔑</div>
          <div>
            <h1>{t("nokey_title")}</h1>
            <p>{t("nokey_text")}</p>
            <button className="primary" onClick={openSettings}>
              {t("open_settings")}
            </button>
          </div>
        </section>
      )}

      <section className="card">
        <h2>{t("try_title")}</h2>
        <TryBox triggerLabel={triggerLabel} />
      </section>

      <section className="card">
        <h2>{t("recent_title")}</h2>
        {entries.length === 0 ? (
          <p className="muted">{t("recent_empty")}</p>
        ) : (
          <ul className="entries">
            {entries.map((e, i) => (
              <EntryRow key={e.at.getTime() + ":" + i} entry={e} />
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function EntryRow({ entry }: { entry: Entry }) {
  const [copied, setCopied] = useState(false);
  const words = entry.text.split(/\s+/).filter(Boolean).length;
  const time = entry.at.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  return (
    <li className="entry">
      <div className="entry-meta">
        <span>{time}</span>
        <span>{t("words", { n: words })}</span>
        <span title={entry.pipeline}>⏱ {t("seconds", { n: (entry.total_ms / 1000).toFixed(1) })}</span>
        {entry.language && <span>{entry.language.toUpperCase()}</span>}
      </div>
      <div className="entry-text">{entry.text}</div>
      <button
        className="ghost"
        onClick={() => {
          navigator.clipboard.writeText(entry.text);
          setCopied(true);
          setTimeout(() => setCopied(false), 1200);
        }}
      >
        {copied ? t("copied") : t("copy")}
      </button>
    </li>
  );
}

function Onboarding({
  settings,
  keys,
  refreshKeys,
  save,
  triggerLabel,
}: {
  settings: Settings;
  keys: KeyStatus;
  refreshKeys: () => void;
  save: (s: Settings) => Promise<Settings>;
  triggerLabel: string;
}) {
  const [step, setStep] = useState(1);
  const hasKey = keys.mistral || keys.gemini;
  const finish = () => save({ ...settings, onboarded: true });

  return (
    <div className="onboarding">
      <div className="ob-card card">
        <div className="brand big">
          <img src="/icon.svg" alt="" />
          <div>
            <h1>{t("ob_welcome")}</h1>
            <p className="muted">{t("ob_intro")}</p>
          </div>
        </div>
        <div className="steps">
          {[1, 2, 3].map((n) => (
            <span key={n} className={n <= step ? "on" : ""} />
          ))}
          <em>{t("ob_step", { n: step })}</em>
        </div>

        {step === 1 && (
          <>
            <h2>{t("ob_keys_title")}</h2>
            <p className="muted">{t("ob_keys_text")}</p>
            <KeyField provider="mistral" saved={keys.mistral} onChange={refreshKeys} />
            <KeyField provider="gemini" saved={keys.gemini} onChange={refreshKeys} />
          </>
        )}
        {step === 2 && (
          <>
            <h2>{t("ob_mic_title")}</h2>
            <p className="muted">{t("ob_mic_text")}</p>
            <MicPicker value={settings.microphone} onChange={(m) => save({ ...settings, microphone: m })} />
          </>
        )}
        {step === 3 && (
          <>
            <h2>{t("ob_try_title")}</h2>
            <p className="muted">{t("ob_try_text", { key: triggerLabel })}</p>
            <TryBox triggerLabel={triggerLabel} />
          </>
        )}

        <div className="ob-actions">
          {step > 1 && <button onClick={() => setStep(step - 1)}>{t("back")}</button>}
          <span className="spacer" />
          {step < 3 ? (
            <button className="primary" disabled={step === 1 && !hasKey} onClick={() => setStep(step + 1)}>
              {t("next")}
            </button>
          ) : (
            <button className="primary" onClick={finish}>
              {t("finish")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

function SettingsPage({
  settings,
  keys,
  refreshKeys,
  save,
}: {
  settings: Settings;
  keys: KeyStatus;
  refreshKeys: () => void;
  save: (s: Settings) => Promise<Settings>;
}) {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [toast, setToast] = useState("");
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => {
    api.appInfo().then(setInfo).catch(() => {});
  }, []);

  async function set<K extends keyof Settings>(key: K, value: Settings[K]) {
    try {
      await save({ ...settings, [key]: value });
      flash(t("saved"));
    } catch (e) {
      flash(errorText(e));
    }
  }

  function flash(msg: string) {
    setToast(msg);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setToast(""), 1600);
  }

  const select = <K extends keyof Settings>(key: K, options: [string, string][]) => (
    <select value={String(settings[key])} onChange={(e) => set(key, e.target.value as Settings[K])}>
      {options.map(([v, label]) => (
        <option key={v} value={v}>
          {label}
        </option>
      ))}
    </select>
  );

  return (
    <div className="page">
      <section className="card">
        <h2>{t("s_activation")}</h2>
        <label className="field">
          <span>{t("trigger")}</span>
          {select(
            "trigger",
            ["lctrl", "rctrl", "ralt"].map((k) => [k, t(`key_${k}` as Key)]),
          )}
          <small className="hint">{t("trigger_hint")}</small>
        </label>
        <label className="check">
          <input type="checkbox" checked={settings.hands_free} onChange={(e) => set("hands_free", e.target.checked)} />
          <span>
            {t("hands_free_opt")}
            <small className="hint block">{t("hands_free_hint")}</small>
          </span>
        </label>
        <label className="check">
          <input
            type="checkbox"
            checked={settings.floating_button}
            onChange={(e) => set("floating_button", e.target.checked)}
          />
          <span>
            {t("floating_opt")}
            <small className="hint block">{t("floating_hint")}</small>
          </span>
        </label>
        <h2 className="sub">{t("s_dictation")}</h2>
        <label className="field">
          <span>{t("dict_lang")}</span>
          {select("dictation_language", [
            ["auto", t("dict_lang_auto")],
            ...Object.entries(SPOKEN),
          ])}
        </label>
        <label className="field">
          <span>{t("level")}</span>
          {select(
            "level",
            ["raw", "clean", "rewrite"].map((k) => [k, t(`level_${k}` as Key)]),
          )}
        </label>
        <label className="field">
          <span>{t("style")}</span>
          {select(
            "style",
            ["formal", "casual", "very-casual"].map((k) => [k, t(`style_${k}` as Key)]),
          )}
        </label>
      </section>

      <section className="card">
        <h2>{t("s_microphone")}</h2>
        <MicPicker value={settings.microphone} onChange={(m) => set("microphone", m)} />
      </section>

      <section className="card">
        <h2>{t("s_providers")}</h2>
        <KeyField provider="mistral" saved={keys.mistral} onChange={refreshKeys} />
        <KeyField provider="gemini" saved={keys.gemini} onChange={refreshKeys} />
        {info && (
          <p className="hint">
            {t("models", { stt: info.stt_model, chat: info.chat_model, fallback: info.fallback_model })}
          </p>
        )}
      </section>

      <section className="card">
        <h2>{t("s_general")}</h2>
        <label className="field">
          <span>{t("ui_language")}</span>
          {select("language", [
            ["auto", t("lang_auto")],
            ["fr", "Français"],
            ["en", "English"],
          ])}
        </label>
        <label className="field">
          <span>{t("appearance")}</span>
          {select("appearance", [
            ["auto", t("app_auto")],
            ["light", t("app_light")],
            ["dark", t("app_dark")],
          ])}
        </label>
        <label className="check">
          <input type="checkbox" checked={settings.autostart} onChange={(e) => set("autostart", e.target.checked)} />
          <span>{t("autostart")}</span>
        </label>
      </section>

      <section className="card">
        <h2>{t("s_about")}</h2>
        {info && <p>{t("version", { v: info.version })}</p>}
        <p className="muted">{t("privacy")}</p>
      </section>

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
