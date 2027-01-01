import { useCallback, useEffect, useRef, useState } from "react";
import {
  api,
  applyTheme,
  hasAnyKey,
  type AppInfo,
  type KeyStatus,
  type Prices,
  type Settings,
} from "./api";
import { AzureKeyField, EngineOrder, KeyField, MicPicker, OfflineLanguages, TryBox, VoiceHelp } from "./components";
import ActivationSettings, { triggerLabel as shortcutLabel } from "./Activation";
import DictionaryPage from "./Dictionary";
import History from "./History";
import Insights, { StatStrip } from "./Insights";
import StylesPage from "./Styles";
import CorrectionPage from "./Correction";
import SyncSettings from "./Sync";
import { Icon, SearchResults, findSettings, reveal, type Page } from "./Search";
import { listen } from "@tauri-apps/api/event";
import { UpdateBanner, UpdateCheck } from "./Updates";
import { useAutoUpdateCheck } from "./updater";
import { SPOKEN, UI_LANGUAGES, errorText, setLanguage, t, type Key } from "./i18n";

export default function App() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [keys, setKeys] = useState<KeyStatus>({ mistral: false, gemini: false, azure: [] });
  const [page, setPage] = useState<Page>("home");
  const [query, setQuery] = useState("");
  const [, rerender] = useState(0);

  useAutoUpdateCheck();
  const refreshKeys = useCallback(() => api.keyStatus().then(setKeys).catch(() => {}), []);

  useEffect(() => {
    api.getSettings().then((s) => {
      setLanguage(s.language);
      applyTheme(s.appearance);
      setSettings(s);
      // Asked once the app state is ready (see getSettings).
      refreshKeys();
    });
    // Shared settings changed on another PC, or from the tray menu.
    const un = listen<Settings>("settings-changed", (e) => {
      setLanguage(e.payload.language);
      applyTheme(e.payload.appearance);
      setSettings(e.payload);
    });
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

  const triggerLabel = shortcutLabel(settings);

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

  const openFound = (e: ReturnType<typeof findSettings>[number]) => {
    setQuery("");
    setPage(e.page);
    setTimeout(() => reveal(e));
  };
  const searching = query.trim() !== "";
  const shown = searching ? null : page;

  return (
    <div className="shell layout">
      <aside className="sidebar">
        <div className="brand">
          <img src="/icon.svg" alt="" />
          <span>{t("app_name")}</span>
        </div>
        <label className="find">
          <Icon name="search" />
          <input
            type="search"
            value={query}
            placeholder={t("find_settings")}
            aria-label={t("find_settings")}
            spellCheck={false}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setQuery("");
              const first = e.key === "Enter" && findSettings(query)[0];
              if (first) openFound(first);
            }}
          />
        </label>
        <nav>
          {(["home", "insights", "dictionary", "styles", "correction", "settings"] as Page[]).map((p) => (
            <button
              key={p}
              className={page === p && !searching ? "on" : ""}
              onClick={() => {
                setQuery("");
                setPage(p);
              }}
            >
              <Icon name={p} />
              {t(`nav_${p}` as Key)}
            </button>
          ))}
        </nav>
      </aside>
      <main className="content">
        {searching && <SearchResults query={query} open={openFound} />}
        {shown === "home" && (
          <Home
            keys={keys}
            historyOn={settings.history !== "off"}
            prices={settings.prices}
            triggerLabel={triggerLabel}
            handsFree={settings.hands_free}
            openSettings={() => setPage("settings")}
          />
        )}
        {shown === "insights" && <Insights settings={settings} save={save} />}
        {shown === "dictionary" && <DictionaryPage voiceCommands={settings.voice_commands} />}
        {shown === "styles" && <StylesPage settings={settings} save={save} />}
        {shown === "correction" && <CorrectionPage settings={settings} save={save} />}
        {shown === "settings" && (
          <SettingsPage settings={settings} keys={keys} refreshKeys={refreshKeys} save={save} />
        )}
      </main>
    </div>
  );
}

function Home({
  keys,
  historyOn,
  prices,
  triggerLabel,
  handsFree,
  openSettings,
}: {
  keys: KeyStatus;
  historyOn: boolean;
  prices: Prices;
  triggerLabel: string;
  handsFree: boolean;
  openSettings: () => void;
}) {
  const ready = hasAnyKey(keys);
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

      <UpdateBanner />
      <StatStrip />

      <details className="card try-card">
        <summary>{t("try_title")}</summary>
        <TryBox triggerLabel={triggerLabel} />
      </details>

      <History historyOn={historyOn} prices={prices} />
    </div>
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
  const hasKey = hasAnyKey(keys);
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
            <AzureKeyField regions={keys.azure} onChange={refreshKeys} />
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

function ClearHistory({ onDone }: { onDone: () => void }) {
  const [confirm, setConfirm] = useState(false);
  if (!confirm) {
    return (
      <button className="danger" onClick={() => setConfirm(true)}>
        {t("history_clear")}
      </button>
    );
  }
  return (
    <div className="key-row confirm-row">
      <span>{t("history_clear_confirm")}</span>
      <button
        className="primary danger-fill"
        onClick={async () => {
          await api.historyClear().catch(() => {});
          setConfirm(false);
          onDone();
        }}
      >
        {t("history_clear_yes")}
      </button>
      <button onClick={() => setConfirm(false)}>{t("dict_cancel")}</button>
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

  async function update(patch: Partial<Settings>) {
    try {
      await save({ ...settings, ...patch });
      flash(t("saved"));
    } catch (e) {
      flash(errorText(e));
    }
  }

  const set = <K extends keyof Settings>(key: K, value: Settings[K]) => update({ [key]: value } as Partial<Settings>);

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
        <ActivationSettings settings={settings} update={update} />
        <h2 className="sub">{t("s_dictation")}</h2>
        <label className="field">
          <span>{t("dict_lang")}</span>
          {select("dictation_language", [
            ["auto", t("dict_lang_auto")],
            ...Object.entries(SPOKEN),
          ])}
        </label>
        <div className="field">
          <span>{t("fav_langs")}</span>
          <div className="lang-favs">
            {[["auto", t("lang_auto_short")] as [string, string], ...Object.entries(SPOKEN)].map(([code, name]) => (
              <label key={code} className={`lang-fav ${settings.favorite_languages.includes(code) ? "on" : ""}`}>
                <input
                  type="checkbox"
                  checked={settings.favorite_languages.includes(code)}
                  onChange={(e) =>
                    set(
                      "favorite_languages",
                      e.target.checked
                        ? [...settings.favorite_languages, code]
                        : settings.favorite_languages.filter((l) => l !== code),
                    )
                  }
                />
                {name}
              </label>
            ))}
          </div>
          <small className="hint">{t("fav_langs_hint")}</small>
        </div>
        <label className="check">
          <input
            type="checkbox"
            checked={settings.voice_commands}
            onChange={(e) => set("voice_commands", e.target.checked)}
          />
          <span>
            {t("voice_commands_opt")}
            <small className="hint block">{t("voice_commands_hint")}</small>
          </span>
        </label>
        {settings.voice_commands && <VoiceHelp />}
        <label className="check">
          <input type="checkbox" checked={settings.learn_words} onChange={(e) => set("learn_words", e.target.checked)} />
          <span>
            {t("learn_words_opt")}
            <small className="hint block">{t("learn_words_hint")}</small>
          </span>
        </label>
      </section>

      <section className="card">
        <h2>{t("s_microphone")}</h2>
        <MicPicker value={settings.microphone} onChange={(m) => set("microphone", m)} />
      </section>

      <section className="card">
        <h2>{t("s_providers")}</h2>
        <AzureKeyField regions={keys.azure} onChange={refreshKeys} />
        <KeyField provider="mistral" saved={keys.mistral} onChange={refreshKeys} />
        <KeyField provider="gemini" saved={keys.gemini} onChange={refreshKeys} />
      </section>

      <section className="card">
        <h2>{t("s_engines")}</h2>
        <EngineOrder settings={settings} keys={keys} models={info?.models ?? {}} update={update} />
      </section>

      <section className="card">
        <h2>{t("s_offline")}</h2>
        <p className="muted">{t("offline_intro")}</p>
        <OfflineLanguages />
      </section>

      <section className="card">
        <h2>{t("s_general")}</h2>
        <label className="field">
          <span>{t("ui_language")}</span>
          {select("language", [["auto", t("lang_auto")], ...UI_LANGUAGES])}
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
        <h2>{t("s_privacy")}</h2>
        <p className="muted">{t("privacy")}</p>
        <label className="field">
          <span>{t("history_keep")}</span>
          {select("history", [
            ["forever", t("history_forever")],
            ["365", t("history_days", { n: 365 })],
            ["30", t("history_days", { n: 30 })],
            ["7", t("history_days", { n: 7 })],
            ["off", t("history_never")],
          ])}
          <small className="hint">{t("history_keep_hint")}</small>
        </label>
        <ClearHistory onDone={() => flash(t("history_cleared"))} />
      </section>

      <section className="card">
        <h2>{t("s_sync")}</h2>
        <SyncSettings />
      </section>

      <section className="card">
        <h2>{t("s_about")}</h2>
        {info && <p>{t("version", { v: info.version })}</p>}
        <UpdateCheck />
      </section>

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
