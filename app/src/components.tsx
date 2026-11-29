import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, KEY_URLS, type Microphones, type Provider } from "./api";
import { errorText, t, type Key } from "./i18n";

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

/** Text box to try a dictation inside the app. */
export function TryBox({ triggerLabel }: { triggerLabel: string }) {
  return <textarea className="try" placeholder={t("try_ph", { key: triggerLabel })} spellCheck={false} />;
}
