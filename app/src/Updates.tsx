import { useCallback, useState } from "react";
import { checkForUpdate, installUpdate, usePendingUpdate } from "./updater";
import { t } from "./i18n";

/** Installs the update found; also started from the tray menu. */
function useInstall() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = useCallback(async () => {
    setBusy(true);
    setError("");
    try {
      await installUpdate();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  }, []);
  return { busy, error, run };
}

function InstallButton({ busy, run }: { busy: boolean; run: () => void }) {
  return (
    <button className="primary" disabled={busy} onClick={run}>
      {busy ? t("upd_installing") : t("upd_install")}
    </button>
  );
}

/** Banner on the home page when a new version is available. */
export function UpdateBanner() {
  const update = usePendingUpdate();
  const { busy, error, run } = useInstall();
  if (!update) return null;
  return (
    <section className="card update-banner">
      <div>
        <strong>{t("upd_available", { v: update.version })}</strong>
        <div className="hint">{t("upd_hint")}</div>
        {error && <div className="error">{error}</div>}
      </div>
      <InstallButton busy={busy} run={run} />
    </section>
  );
}

/** "Check for updates" in the settings. */
export function UpdateCheck() {
  const update = usePendingUpdate();
  const install = useInstall();
  const [state, setState] = useState<"idle" | "checking" | "uptodate" | "error">("idle");
  const [error, setError] = useState("");
  return (
    <div className="key-row update-row">
      <button
        disabled={state === "checking"}
        onClick={async () => {
          setState("checking");
          try {
            const u = await checkForUpdate();
            setState(u ? "idle" : "uptodate");
          } catch (e) {
            setError(String(e));
            setState("error");
          }
        }}
      >
        {state === "checking" ? t("upd_checking") : t("upd_check")}
      </button>
      <span className="hint">
        {update
          ? t("upd_available", { v: update.version })
          : state === "uptodate"
            ? t("upd_uptodate")
            : state === "error"
              ? t("upd_error", { msg: error.slice(0, 120) })
              : ""}
      </span>
      {update && <InstallButton busy={install.busy} run={install.run} />}
      {install.error && <div className="error">{install.error}</div>}
    </div>
  );
}
