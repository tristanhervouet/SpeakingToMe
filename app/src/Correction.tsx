import { useState } from "react";
import { api, CATEGORIES, type Category, type CategoryStyle, type Settings } from "./api";
import { formatShortcut } from "./Activation";
import { errorText, t, type Key } from "./i18n";

/** Ctrl, Shift, Alt and Windows keys, left, right or either. */
const MODIFIERS = [0x10, 0x11, 0x12, 0x5b, 0x5c, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5];

/** Corrections that use the text already in the field, per kind of app. */
export default function CorrectionPage({
  settings,
  save,
}: {
  settings: Settings;
  save: (s: Settings) => Promise<Settings>;
}) {
  const [error, setError] = useState("");
  const [capturing, setCapturing] = useState(false);
  const [keyError, setKeyError] = useState("");

  async function record() {
    setCapturing(true);
    try {
      const s = await api.captureShortcut();
      // A modifier alone would fire with every Ctrl+C.
      const alone = s && !s.ctrl && !s.shift && !s.alt && !s.win && MODIFIERS.includes(s.vk);
      if (alone) setKeyError(t("correct_key_alone"));
      else if (s) {
        setKeyError("");
        await save({ ...settings, correct_shortcut: s });
      }
    } catch (e) {
      setKeyError(errorText(e));
    } finally {
      setCapturing(false);
    }
  }

  async function set(cat: Category, patch: Partial<CategoryStyle>) {
    const styles = { ...settings.styles, [cat]: { ...settings.styles[cat], ...patch } };
    await save({ ...settings, styles }).catch((e) => setError(errorText(e)));
  }

  return (
    <div className="page">
      <section className="card">
        <h1>{t("correction_title")}</h1>
        <p className="muted">{t("correction_intro")}</p>
        <div className="set-table correction">
          <div className="set-head">
            <span>{t("col_app")}</span>
            <span>{t("field_text_opt")}</span>
            <span>{t("sentence_opt")}</span>
          </div>
          {CATEGORIES.map((cat) => {
            const cs = settings.styles[cat] ?? { style: "formal", level: "clean" };
            // Rewriting the sentence needs the field's text and a rewrite.
            const sentenceOff = !cs.use_field_text || cs.level === "raw";
            return (
              <div key={cat} className="set-row">
                <div>
                  <div className="cat-name">{t(`cat_${cat}` as Key)}</div>
                  <div className="hint">{t(`cat_${cat}_ex` as Key)}</div>
                </div>
                <Toggle
                  on={!!cs.use_field_text}
                  label={t("field_text_opt")}
                  onChange={(on) => set(cat, on ? { use_field_text: true } : { use_field_text: false, rewrite_sentence: false })}
                />
                <Toggle
                  on={!!cs.rewrite_sentence && !sentenceOff}
                  disabled={sentenceOff}
                  title={cs.level === "raw" ? t("sentence_needs_rewrite") : t("sentence_needs_field")}
                  label={t("sentence_opt")}
                  onChange={(on) => set(cat, { rewrite_sentence: on })}
                />
              </div>
            );
          })}
        </div>
        {error && <div className="error">{error}</div>}
      </section>

      <section className="card">
        <h2>{t("correct_now_title")}</h2>
        <p className="muted">{t("correct_now_intro")}</p>
        <div className="shortcut-line">
          <button className={capturing ? "primary pulse" : ""} disabled={capturing} onClick={record}>
            {capturing ? t("capture_wait") : t("capture_start")}
          </button>
          {settings.correct_shortcut ? (
            <span className="keys" aria-label={formatShortcut(settings.correct_shortcut)}>
              {formatShortcut(settings.correct_shortcut)
                .split(" + ")
                .map((k, i) => (
                  <span key={i}>
                    {i > 0 && <span className="plus">+</span>}
                    <kbd>{k}</kbd>
                  </span>
                ))}
            </span>
          ) : (
            <span className="muted">{t("correct_key_none")}</span>
          )}
          {settings.correct_shortcut && !capturing && (
            <button className="ghost" onClick={() => save({ ...settings, correct_shortcut: null })}>
              {t("correct_key_remove")}
            </button>
          )}
        </div>
        <p className="hint">{capturing ? t("capture_hint") : t("correct_now_hint")}</p>
        {keyError && <div className="error">{keyError}</div>}
      </section>

      <section className="card">
        <h2>{t("correction_how")}</h2>
        <dl className="legend">
          <dt>{t("field_text_opt")}</dt>
          <dd>{t("field_text_hint")}</dd>
          <dt>{t("sentence_opt")}</dt>
          <dd>{t("sentence_hint")}</dd>
        </dl>
        <p className="hint">{t("correction_privacy")}</p>
      </section>
    </div>
  );
}

function Toggle({
  on,
  label,
  disabled,
  title,
  onChange,
}: {
  on: boolean;
  label: string;
  disabled?: boolean;
  title?: string;
  onChange: (on: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      className={`switch${on ? " on" : ""}`}
      disabled={disabled}
      title={disabled ? title : undefined}
      onClick={() => onChange(!on)}
    >
      <span className="knob" />
    </button>
  );
}
