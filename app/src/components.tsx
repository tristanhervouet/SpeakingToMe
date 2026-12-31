import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  api,
  KEY_URLS,
  REWRITE_ENGINES,
  STT_ENGINES,
  type KeyStatus,
  type Microphones,
  type OfflineLanguage,
  type OfflineProgress,
  type Provider,
  type Settings,
} from "./api";
import { SPOKEN, errorText, t, type Key } from "./i18n";

/** One provider's API key: status, entry field, check and save. */
export function KeyField({
  provider,
  saved,
  onChange,
}: {
  provider: Provider;
  saved: boolean;
  onChange: () => void;
}) {
  const [editing, setEditing] = useState(!saved);
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => setEditing(!saved), [saved]);

  async function save() {
    setBusy(true);
    setError("");
    try {
      await api.setApiKey(provider, value);
      setValue("");
      setEditing(false);
      onChange();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function remove() {
    await api.removeApiKey(provider).catch(() => {});
    onChange();
  }

  return (
    <div className="key-field">
      <div className="key-head">
        <div>
          <div className="key-name">
            {t(`provider_${provider}` as Key)}
            {saved && <span className="badge ok">{t("key_saved")}</span>}
          </div>
          <div className="hint">{t(`provider_${provider}_hint` as Key)}</div>
        </div>
        <button className="link" onClick={() => openUrl(KEY_URLS[provider])}>
          {t("key_get")} ↗
        </button>
      </div>
      {editing ? (
        <div className="key-row">
          <input
            type="password"
            spellCheck={false}
            autoComplete="off"
            placeholder={t("key_ph")}
            value={value}
            onChange={(e) => setValue(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && value && save()}
          />
          <button className="primary" disabled={!value || busy} onClick={save}>
            {busy ? t("key_checking") : t("key_save")}
          </button>
        </div>
      ) : (
        <div className="key-row">
          <span className="muted">🔒 {t("key_set")}</span>
          <span className="spacer" />
          <button onClick={() => setEditing(true)}>{t("key_replace")}</button>
          <button className="danger" onClick={remove}>
            {t("key_remove")}
          </button>
        </div>
      )}
      {error && <div className="error">{error}</div>}
    </div>
  );
}

/** Azure region names, as the Azure portal shows them. */
const AZURE_REGIONS: Record<string, string> = {
  swedencentral: "Sweden Central",
  westeurope: "West Europe",
  northeurope: "North Europe",
  southeastasia: "Southeast Asia (Singapore)",
  centralindia: "Central India",
  eastus: "East US",
  centralus: "Central US",
  westus: "West US",
  westus2: "West US 2",
};

/** Azure Speech keys: one per region, the region is found from the key. */
export function AzureKeyField({ regions, onChange }: { regions: string[]; onChange: () => void }) {
  const [adding, setAdding] = useState(regions.length === 0);
  const [value, setValue] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (regions.length === 0) setAdding(true);
  }, [regions.length]);

  async function save() {
    setBusy(true);
    setError("");
    try {
      await api.setApiKey("azure", value);
      setValue("");
      setAdding(false);
      onChange();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function remove(region: string) {
    await api.removeApiKey(`azure:${region}`).catch(() => {});
    onChange();
  }

  return (
    <div className="key-field">
      <div className="key-head">
        <div>
          <div className="key-name">
            {t("provider_azure")}
            {regions.length > 0 && <span className="badge ok">{t("key_saved")}</span>}
          </div>
          <div className="hint">{t("provider_azure_hint")}</div>
        </div>
        <button className="link" onClick={() => openUrl(KEY_URLS.azure)}>
          {t("key_get")} ↗
        </button>
      </div>
      {regions.map((r) => (
        <div key={r} className="key-row region-row">
          <span className="muted">
            🔒 {t("key_region", { region: AZURE_REGIONS[r] ?? r })}
          </span>
          <span className="spacer" />
          <button className="danger" onClick={() => remove(r)}>
            {t("key_remove")}
          </button>
        </div>
      ))}
      {adding ? (
        <div className="key-row">
          <input
            type="password"
            spellCheck={false}
            autoComplete="off"
            placeholder={t("key_ph")}
            value={value}
            onChange={(e) => setValue(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && value && save()}
          />
          <button className="primary" disabled={!value || busy} onClick={save}>
            {busy ? t("key_checking") : t("key_save")}
          </button>
          {regions.length > 0 && <button onClick={() => setAdding(false)}>{t("dict_cancel")}</button>}
        </div>
      ) : (
        <button className="link" onClick={() => setAdding(true)}>
          + {t("key_azure_add")}
        </button>
      )}
      {error && <div className="error">{error}</div>}
    </div>
  );
}

/** Whether an engine has the key it needs. */
function engineReady(kind: "stt" | "rewrite", id: string, keys: KeyStatus): boolean {
  if (id === "mai") return keys.azure.length > 0;
  if (id === "voxtral" || id === "mistral") return keys.mistral;
  if (id === "gemini") return keys.gemini;
  return kind === "stt";
}

/** The two ordered lists of engines: transcription, then rewrite. */
export function EngineOrder({
  settings,
  keys,
  models,
  update,
}: {
  settings: Settings;
  keys: KeyStatus;
  models: Record<string, string>;
  update: (patch: Partial<Settings>) => Promise<void>;
}) {
  const lists = [
    { kind: "stt" as const, field: "stt_order" as const, order: settings.stt_order ?? [...STT_ENGINES], title: t("engines_stt") },
    {
      kind: "rewrite" as const,
      field: "rewrite_order" as const,
      order: settings.rewrite_order ?? [...REWRITE_ENGINES],
      title: t("engines_rewrite"),
    },
  ];
  const off = settings.engines_off ?? [];

  const move = (field: "stt_order" | "rewrite_order", order: string[], i: number, by: number) => {
    const next = [...order];
    [next[i], next[i + by]] = [next[i + by], next[i]];
    return update({ [field]: next });
  };
  const toggle = (id: string) =>
    update({ engines_off: off.includes(id) ? off.filter((x) => x !== id) : [...off, id] });

  return (
    <div className="engines">
      <p className="hint">{t("engines_intro")}</p>
      {lists.map(({ kind, field, order, title }) => {
        let rank = 0;
        return (
          <div key={kind} className="engine-list">
            <div className="engine-title">{title}</div>
            {order.map((id, i) => {
              const key = `${kind}:${id}`;
              const on = !off.includes(key);
              const ready = engineReady(kind, id, keys);
              const used = on && ready;
              if (used) rank++;
              return (
                <div key={id} className={`engine-row ${used ? "" : "unused"}`}>
                  <span className="engine-rank">{used ? rank : "–"}</span>
                  <label className="engine-name">
                    <input type="checkbox" checked={on} onChange={() => toggle(key)} />
                    <span>
                      {t(`engine_${kind}_${id}` as Key)}
                      {models[key] && <small className="hint"> · {models[key]}</small>}
                      {!ready && <span className="badge">{t("engine_no_key")}</span>}
                    </span>
                  </label>
                  <button
                    className="icon"
                    title={t("engine_up")}
                    aria-label={t("engine_up")}
                    disabled={i === 0}
                    onClick={() => move(field, order, i, -1)}
                  >
                    ↑
                  </button>
                  <button
                    className="icon"
                    title={t("engine_down")}
                    aria-label={t("engine_down")}
                    disabled={i === order.length - 1}
                    onClick={() => move(field, order, i, 1)}
                  >
                    ↓
                  </button>
                </div>
              );
            })}
            {kind === "rewrite" && <small className="hint">{t("engines_rewrite_hint")}</small>}
          </div>
        );
      })}
    </div>
  );
}

/** Microphone choice with a live level meter. */
export function MicPicker({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [mics, setMics] = useState<Microphones>({ devices: [], default: null });
  const [testing, setTesting] = useState(false);
  const [level, setLevel] = useState(0);
  const [error, setError] = useState("");

  useEffect(() => {
    api.listMicrophones().then(setMics).catch(() => {});
    const un = listen<number>("mic-level", (e) => setLevel(e.payload));
    return () => {
      un.then((f) => f());
      api.micTestStop().catch(() => {});
    };
  }, []);

  async function toggle() {
    setError("");
    if (testing) {
      await api.micTestStop();
      setTesting(false);
      return;
    }
    try {
      await api.micTestStart(value);
      setTesting(true);
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function pick(v: string) {
    if (testing) {
      await api.micTestStop();
      setTesting(false);
    }
    onChange(v);
  }

  const known = value === "" || mics.devices.includes(value);
  return (
    <div className="mic">
      <div className="key-row">
        <select value={value} onChange={(e) => pick(e.target.value)}>
          <option value="">{mics.default ? t("mic_auto", { name: mics.default }) : t("mic_auto_none")}</option>
          {mics.devices.map((d) => (
            <option key={d} value={d}>
              {d}
            </option>
          ))}
          {!known && <option value={value}>{value}</option>}
        </select>
        <button onClick={toggle}>{testing ? t("mic_stop") : t("mic_test")}</button>
      </div>
      <div className={`meter ${testing ? "on" : ""}`}>
        <div style={{ width: `${Math.min(100, Math.sqrt(level) * 100)}%` }} />
      </div>
      <div className="hint">{t("mic_hint")}</div>
      {error && <div className="error">{error}</div>}
    </div>
  );
}

/** Offline dictation: each language is downloaded on its own (Settings). */
export function OfflineLanguages() {
  const [langs, setLangs] = useState<OfflineLanguage[]>([]);
  const [busy, setBusy] = useState("");
  const [progress, setProgress] = useState(0);
  const [error, setError] = useState("");
  const refresh = () =>
    api
      .offlineLanguages()
      .then((l) => {
        const order = Object.keys(SPOKEN);
        setLangs([...(l ?? [])].sort((a, b) => order.indexOf(a.lang) - order.indexOf(b.lang)));
      })
      .catch(() => {});

  useEffect(() => {
    refresh();
    const un = listen<OfflineProgress>("offline-progress", (e) =>
      setProgress(e.payload.total ? e.payload.done / e.payload.total : 0),
    );
    return () => {
      un.then((f) => f());
    };
  }, []);

  async function download(lang: string) {
    setError("");
    setBusy(lang);
    setProgress(0);
    try {
      await api.offlineDownload(lang);
    } catch (e) {
      setError(errorText(e));
    }
    setBusy("");
    refresh();
  }

  async function remove(lang: string) {
    setError("");
    await api.offlineRemove(lang).catch((e) => setError(errorText(e)));
    refresh();
  }

  const name = (code: string) => SPOKEN[code] ?? code;
  const mb = (bytes: number) => String(Math.max(1, Math.round(bytes / 1_000_000)));
  return (
    <div className="offline-langs">
      {langs.map((l) => (
        <div key={l.lang} className="offline-row">
          <span className="offline-name">
            {name(l.lang)}
            {l.shared.length > 0 && (
              <small className="hint"> {t("offline_with", { langs: l.shared.map(name).join(", ") })}</small>
            )}
          </span>
          {busy === l.lang ? (
            <span className="offline-progress">
              <span className="meter on">
                <span style={{ width: `${Math.round(progress * 100)}%` }} />
              </span>
              {Math.round(progress * 100)} %
            </span>
          ) : l.installed ? (
            <span className="offline-done">
              <span className="offline-ok">✓ {t("offline_installed")}</span>
              <button className="ghost danger" disabled={!!busy} onClick={() => remove(l.lang)}>
                {t("offline_remove")}
              </button>
            </span>
          ) : (
            <button disabled={!!busy} onClick={() => download(l.lang)}>
              {t("offline_download", { size: mb(l.size) })}
            </button>
          )}
        </div>
      ))}
      {error && <div className="error">{error}</div>}
    </div>
  );
}

/** Text box to try a dictation inside the app. */
export function TryBox({ triggerLabel }: { triggerLabel: string }) {
  return <textarea className="try" placeholder={t("try_ph", { key: triggerLabel })} spellCheck={false} />;
}

/** The spoken commands and instructions, grouped (Settings and Dictionary pages). */
export function VoiceHelp() {
  const chips = (list: string) =>
    list.split(" · ").map((item) => {
      const [said, does] = item.split(" = ");
      return (
        <li key={item}>
          <span className="vh-chip">{said}</span>
          {does && <span className="vh-does">{does}</span>}
        </li>
      );
    });
  const example = (title: Key, said: Key, note: Key) => (
    <div className="vh-group">
      <h4>{t(title)}</h4>
      <p>
        <span className="vh-chip">{t(said)}</span>
        <span className="vh-does vh-note">{t(note)}</span>
      </p>
    </div>
  );
  return (
    <div className="voice-help">
      <div className="vh-group">
        <h4>{t("vc_format")}</h4>
        <ul className="vh-chips">{chips(t("voice_commands_list"))}</ul>
        <p className="hint">{t("voice_commands_note")}</p>
      </div>
      <div className="vh-group">
        <h4>{t("vc_alone")}</h4>
        <ul className="vh-rows">{chips(t("vc_alone_list"))}</ul>
      </div>
      <div className="vh-group">
        <h4>{t("vc_rewrite")}</h4>
        <ul className="vh-chips">{chips(t("vc_rewrite_list"))}</ul>
      </div>
      {example("vc_translate", "vc_translate_ex", "vc_translate_note")}
      {example("vc_reply", "vc_reply_ex", "vc_reply_note")}
      {example("vc_snippet", "vc_snippet_ex", "vc_snippet_note")}
    </div>
  );
}
