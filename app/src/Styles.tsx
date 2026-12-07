import { useEffect, useState } from "react";
import { api, CATEGORIES, type AppRule, type Category, type CategoryStyle, type Settings } from "./api";
import { errorText, t, type Key } from "./i18n";

const STYLES = ["formal", "casual", "very-casual"];
const LEVELS = ["raw", "clean", "rewrite"];

/** The part of a "Name: description" text after the colon. */
function describe(key: string): string {
  const text = t(key as Key);
  const i = text.indexOf(":");
  return i < 0 ? text : text.slice(i + 1).trim();
}

/** Longest instructions, as in the settings (MAX_INSTRUCTIONS). */
const MAX_INSTRUCTIONS = 600;

/** The user's own instructions for one kind of app: a link, then a text box. */
function Instructions({ name, value, onSave }: { name: string; value: string; onSave: (v: string) => void }) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(value);
  const close = () => {
    setOpen(false);
    if (draft.trim() !== value) onSave(draft.trim());
  };
  if (!open) {
    return (
      <div className="instr">
        {value ? (
          <button className="instr-set" onClick={() => setOpen(true)} title={t("instr_edit")}>
            <span className="instr-label">{t("instr_title")}</span>
            <span className="instr-text">{value}</span>
          </button>
        ) : (
          <button className="link" onClick={() => setOpen(true)}>
            + {t("instr_add")}
          </button>
        )}
      </div>
    );
  }
  return (
    <div className="instr">
      <textarea
        autoFocus
        rows={3}
        maxLength={MAX_INSTRUCTIONS}
        aria-label={`${name} · ${t("instr_title")}`}
        placeholder={t("instr_placeholder")}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={close}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setDraft(value);
            setOpen(false);
          }
        }}
      />
      <div className="hint">{t("instr_hint")}</div>
    </div>
  );
}

/** Writing style per kind of app, and the category of each app. */
export default function StylesPage({
  settings,
  save,
}: {
  settings: Settings;
  save: (s: Settings) => Promise<Settings>;
}) {
  const [apps, setApps] = useState<AppRule[]>([]);
  const [error, setError] = useState("");

  const refresh = () => api.appsList().then(setApps).catch((e) => setError(errorText(e)));
  useEffect(() => {
    refresh();
  }, []);

  async function setStyle(cat: Category, patch: Partial<CategoryStyle>) {
    const styles = { ...settings.styles, [cat]: { ...settings.styles[cat], ...patch } };
    await save({ ...settings, styles }).catch((e) => setError(errorText(e)));
  }

  async function setCategory(exe: string, category: string) {
    await api.appSetCategory(exe, category).catch((e) => setError(errorText(e)));
    refresh();
  }

  const catName = (c: string) => t(`cat_${c}` as Key);

  return (
    <div className="page">
      <section className="card">
        <h1>{t("styles_title")}</h1>
        <p className="muted">{t("styles_intro")}</p>
        <div className="set-table">
          <div className="set-head">
            <span>{t("col_app")}</span>
            <span>{t("style")}</span>
            <span>{t("level")}</span>
          </div>
          {CATEGORIES.map((cat) => {
            const cs = settings.styles[cat] ?? { style: "formal", level: "clean" };
            return (
              <div key={cat} className="set-row">
                <div>
                  <div className="cat-name">{catName(cat)}</div>
                  <div className="hint">{t(`cat_${cat}_ex` as Key)}</div>
                </div>
                <select
                  className="choice"
                  aria-label={`${catName(cat)} · ${t("style")}`}
                  value={cs.style}
                  onChange={(e) => setStyle(cat, { style: e.target.value })}
                >
                  {STYLES.map((s) => (
                    <option key={s} value={s}>
                      {t(`short_${s}` as Key)}
                    </option>
                  ))}
                </select>
                <select
                  className="choice"
                  aria-label={`${catName(cat)} · ${t("level")}`}
                  value={cs.level}
                  onChange={(e) => setStyle(cat, { level: e.target.value })}
                >
                  {LEVELS.map((l) => (
                    <option key={l} value={l}>
                      {t(`short_${l}` as Key)}
                    </option>
                  ))}
                </select>
                <Instructions
                  key={`${cat}:${cs.instructions ?? ""}`}
                  name={catName(cat)}
                  value={cs.instructions ?? ""}
                  onSave={(instructions) => setStyle(cat, { instructions })}
                />
              </div>
            );
          })}
        </div>
        {error && <div className="error">{error}</div>}
      </section>

      <section className="card">
        <h2>{t("styles_legend")}</h2>
        <div className="legend-cols">
          <div>
            <h3 className="legend-title">{t("style")}</h3>
            <dl className="legend">
              {STYLES.map((s) => (
                <div key={s}>
                  <dt>{t(`short_${s}` as Key)}</dt>
                  <dd>{describe(`style_${s}`)}</dd>
                </div>
              ))}
            </dl>
          </div>
          <div>
            <h3 className="legend-title">{t("level")}</h3>
            <dl className="legend">
              {LEVELS.map((l) => (
                <div key={l}>
                  <dt>{t(`short_${l}` as Key)}</dt>
                  <dd>{describe(`level_${l}`)}</dd>
                </div>
              ))}
            </dl>
          </div>
        </div>
      </section>

      <section className="card">
        <h2>{t("apps_title")}</h2>
        <p className="muted">{t("apps_intro")}</p>
        {apps.length === 0 ? (
          <p className="muted">{t("apps_empty")}</p>
        ) : (
          <ul className="app-list">
            {apps.map((a) => (
              <li key={a.exe} className="app-row">
                <span className="app-name">{a.exe}</span>
                <select className="choice" value={a.category} onChange={(e) => setCategory(a.exe, e.target.value)}>
                  <option value="auto">
                    {t(a.is_browser ? "apps_by_site" : "apps_auto", { cat: catName(a.detected) })}
                  </option>
                  {CATEGORIES.map((c) => (
                    <option key={c} value={c}>
                      {catName(c)}
                    </option>
                  ))}
                </select>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
