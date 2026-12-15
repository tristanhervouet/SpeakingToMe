import { useState } from "react";
import { api, type Settings, type Shortcut } from "./api";
import { t, type Key } from "./i18n";

/** "Ctrl + Maj + D", "Souris X2", "Ctrl gauche"... */
export function formatShortcut(s: Shortcut | null | undefined): string {
  if (!s) return "";
  const parts: string[] = [];
  if (s.ctrl) parts.push(t("mod_ctrl"));
  if (s.shift) parts.push(t("mod_shift"));
  if (s.alt) parts.push(t("mod_alt"));
  if (s.win) parts.push("Win");
  const mouse: Record<string, Key> = { "mouse-middle": "mouse_middle", "mouse-x1": "mouse_x1", "mouse-x2": "mouse_x2" };
  parts.push(mouse[s.key_name] ? t(mouse[s.key_name]) : s.key_name);
  return parts.join(" + ");
}

/** Label of the current dictation shortcut. */
export function triggerLabel(settings: Settings): string {
  if (settings.trigger === "custom") return formatShortcut(settings.custom_shortcut);
  return t(`key_${settings.trigger}` as Key);
}

/** Shortcut, hold time, hands-free and floating button settings. */
export default function ActivationSettings({
  settings,
  update,
}: {
  settings: Settings;
  update: (patch: Partial<Settings>) => Promise<void>;
}) {
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) => update({ [key]: value } as Partial<Settings>);
  const [capturing, setCapturing] = useState(false);

  async function record() {
    setCapturing(true);
    try {
      const s = await api.captureShortcut();
      if (s) await update({ custom_shortcut: s, trigger: "custom" });
    } finally {
      setCapturing(false);
    }
  }

  const presets = ["lctrl", "rctrl", "ralt"];
  return (
    <>
      <label className="field">
        <span>{t("trigger")}</span>
        <select value={settings.trigger} onChange={(e) => set("trigger", e.target.value)}>
          {presets.map((k) => (
            <option key={k} value={k}>
              {t(`key_${k}` as Key)}
            </option>
          ))}
          {settings.custom_shortcut && (
            <option value="custom">
              {t("custom_shortcut")} : {formatShortcut(settings.custom_shortcut)}
            </option>
          )}
        </select>
      </label>
      <div className="key-row shortcut-row">
        <button className={capturing ? "primary pulse" : ""} disabled={capturing} onClick={record}>
          {capturing ? t("capture_wait") : t("capture_start")}
        </button>
        <span className="hint">{capturing ? t("capture_hint") : t("trigger_hint")}</span>
      </div>

      <label className="field range-field">
        <span>
          {t("hold_time")} <em>{t("seconds", { n: (settings.hold_ms / 1000).toFixed(2) })}</em>
        </span>
        <input
          type="range"
          min={100}
          max={1500}
          step={50}
          value={settings.hold_ms}
          onChange={(e) => set("hold_ms", Number(e.target.value))}
        />
        <small className="hint">{t("hold_hint")}</small>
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
          checked={settings.quiet_playback}
          onChange={(e) => set("quiet_playback", e.target.checked)}
        />
        <span>
          {t("quiet_playback_opt")}
          <small className="hint block">{t("quiet_playback_hint")}</small>
        </span>
      </label>

      <label className="check">
        <input
          type="checkbox"
          checked={settings.dictation_sounds}
          onChange={(e) => set("dictation_sounds", e.target.checked)}
        />
        <span>
          {t("dictation_sounds_opt")}
          <small className="hint block">{t("dictation_sounds_hint")}</small>
        </span>
      </label>

      <label className="check">
        <input
          type="checkbox"
          checked={settings.insert_effect}
          onChange={(e) => set("insert_effect", e.target.checked)}
        />
        <span>
          {t("insert_effect_opt")}
          <small className="hint block">{t("insert_effect_hint")}</small>
        </span>
      </label>

      <h2 className="sub">{t("s_button")}</h2>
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
      {settings.floating_button && (
        <div className="button-options">
          <div className="field">
            <span>{t("button_size")}</span>
            <div className="segmented">
              {["small", "medium", "large"].map((s) => (
                <button key={s} className={settings.button_size === s ? "on" : ""} onClick={() => set("button_size", s)}>
                  {t(`size_${s}` as Key)}
                </button>
              ))}
            </div>
          </div>
          <label className="field range-field">
            <span>
              {t("button_opacity")} <em>{settings.button_opacity} %</em>
            </span>
            <input
              type="range"
              min={15}
              max={100}
              step={5}
              value={settings.button_opacity}
              onChange={(e) => set("button_opacity", Number(e.target.value))}
            />
            <small className="hint">{t("button_opacity_hint")}</small>
          </label>
          <button onClick={() => api.resetButtonPosition()}>{t("button_recenter")}</button>
        </div>
      )}
    </>
  );
}
