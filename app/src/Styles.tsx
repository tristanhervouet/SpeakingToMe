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

/** Style and correction level per kind of app, and the category of each app. */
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
        <div className="cat-grid">
          {CATEGORIES.map((cat) => {
            const cs = settings.styles[cat] ?? { style: "formal", level: "clean" };
            return (
              <div key={cat} className="cat-card">
                <div className="cat-name">{catName(cat)}</div>
                <div className="hint">{t(`cat_${cat}_ex` as Key)}</div>
                <label className="field compact">
                  <span>{t("style")}</span>
                  <select value={cs.style} onChange={(e) => setStyle(cat, { style: e.target.value })}>
                    {STYLES.map((s) => (
                      <option key={s} value={s}>
                        {t(`short_${s}` as Key)}
                      </option>
                    ))}
                  </select>
                  <small className="hint">{describe(`style_${cs.style}`)}</small>
                </label>
                <label className="field compact">
                  <span>{t("level")}</span>
                  <select value={cs.level} onChange={(e) => setStyle(cat, { level: e.target.value })}>
                    {LEVELS.map((l) => (
                      <option key={l} value={l}>
                        {t(`short_${l}` as Key)}
                      </option>
                    ))}
                  </select>
                  <small className="hint">{describe(`level_${cs.level}`)}</small>
                </label>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={!!cs.use_field_text}
                    onChange={(e) => setStyle(cat, { use_field_text: e.target.checked })}
                  />
                  <span>{t("field_text_opt")}</span>
                </label>
                {cs.use_field_text && cs.level !== "raw" && (
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={!!cs.rewrite_sentence}
                      onChange={(e) => setStyle(cat, { rewrite_sentence: e.target.checked })}
                    />
                    <span>{t("sentence_opt")}</span>
                  </label>
                )}
              </div>
            );
          })}
        </div>
        <p className="hint">{t("field_text_hint")}</p>
        <p className="hint">{t("sentence_hint")}</p>
        {error && <div className="error">{error}</div>}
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
                <select value={a.category} onChange={(e) => setCategory(a.exe, e.target.value)}>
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
