import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { api, type DirSuggestion, type SyncStatus } from "./api";
import { errorText, t } from "./i18n";

function ago(ms: number): string {
  if (!ms) return t("sync_never");
  const s = Math.round((Date.now() - ms) / 1000);
  if (s < 60) return t("sync_just_now");
  if (s < 3600) return t("sync_min_ago", { n: Math.round(s / 60) });
  return new Date(ms).toLocaleString(undefined, { dateStyle: "short", timeStyle: "short" });
}

/** Settings section: sync between PCs through a cloud-synced folder. */
export default function SyncSettings() {
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [dirs, setDirs] = useState<DirSuggestion[]>([]);
  const [dir, setDir] = useState("");
  const [pass, setPass] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [, tick] = useState(0);

  const refresh = () => api.syncStatus().then(setStatus).catch(() => {});
  useEffect(() => {
    refresh();
    api.suggestSyncDirs().then((d) => {
      setDirs(d);
      if (d.length) setDir((cur) => cur || d[0].path);
    });
    const un = listen("sync-status", refresh);
    const timer = window.setInterval(() => tick((n) => n + 1), 30_000);
    return () => {
      un.then((f) => f());
      window.clearInterval(timer);
    };
  }, []);

  async function browse() {
    const picked = await open({ directory: true, defaultPath: dir || undefined }).catch(() => null);
    if (typeof picked === "string") setDir(picked);
  }

  async function enable() {
    setBusy(true);
    setError("");
    try {
      await api.syncEnable(dir, pass);
      setPass("");
      refresh();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  if (!status) return null;

  if (status.enabled) {
    return (
      <div className="sync">
        <p>
          <span className={`dot ${status.error ? "bad" : "ok"}`} /> {t("sync_on")}{" "}
          <span className="muted">· {t("sync_devices", { n: status.devices })}</span>
        </p>
        <p className="hint mono">{status.dir}</p>
        <p className="hint">
          {t("sync_last", { when: ago(status.last_sync) })}
          {status.error && <span className="error"> · {errorText(status.error)}</span>}
        </p>
        <div className="key-row">
          <button
            disabled={status.busy || busy}
            onClick={async () => {
              setBusy(true);
              await api.syncNow().catch((e) => setError(errorText(e)));
              setBusy(false);
              refresh();
            }}
          >
            {busy || status.busy ? t("sync_running") : t("sync_now")}
          </button>
          <button className="danger" onClick={() => api.syncDisable().then(refresh)}>
            {t("sync_disable")}
          </button>
        </div>
        {error && <div className="error">{error}</div>}
      </div>
    );
  }

  return (
    <div className="sync">
      <p className="muted">{t("sync_intro")}</p>
      <label className="field">
        <span>{t("sync_folder")}</span>
        <div className="key-row">
          <input value={dir} onChange={(e) => setDir(e.target.value)} placeholder={t("sync_folder_ph")} spellCheck={false} />
          <button onClick={browse}>{t("sync_browse")}</button>
        </div>
        {dirs.length > 0 && (
          <div className="lang-favs">
            {dirs.map((d) => (
              <button key={d.path} className={`lang-fav ${d.path === dir ? "on" : ""}`} onClick={() => setDir(d.path)}>
                {d.label}
              </button>
            ))}
          </div>
        )}
      </label>
      <label className="field">
        <span>{t("sync_pass")}</span>
        <input
          type="password"
          value={pass}
          autoComplete="new-password"
          onChange={(e) => setPass(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && enable()}
        />
        <small className="hint">{t("sync_pass_hint")}</small>
      </label>
      <button className="primary" disabled={busy || !dir.trim() || pass.length < 8} onClick={enable}>
        {busy ? t("sync_running") : t("sync_enable")}
      </button>
      {error && <div className="error">{error}</div>}
    </div>
  );
}
