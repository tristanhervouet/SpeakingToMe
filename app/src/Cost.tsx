import { useEffect, useState } from "react";
import type { Prices, Settings, Stats, Usage } from "./api";
import { t, type Key } from "./i18n";

/** Estimated cost of what the voice services consumed, in US dollars. */
export function costOf(u: Usage, p: Prices): { mistral: number; gemini: number; azure: number; total: number } {
  const mistral =
    (u.mistral_audio_ms / 60_000) * p.mistral_stt_per_min +
    (u.mistral_in * p.mistral_in + u.mistral_out * p.mistral_out) / 1e6 +
    ((u.mistral_small_in ?? 0) * p.mistral_small_in + (u.mistral_small_out ?? 0) * p.mistral_small_out) / 1e6;
  const gemini = (u.gemini_in * p.gemini_in + u.gemini_out * p.gemini_out) / 1e6;
  const azure = ((u.azure_audio_ms ?? 0) / 60_000) * (p.azure_stt_per_min ?? 0);
  return { mistral, gemini, azure, total: mistral + gemini + azure };
}

/** "$0.42", or more decimals for small amounts ("$0.0012"). */
export function usd(n: number): string {
  const digits = n > 0 && n < 0.01 ? 4 : 2;
  return n.toLocaleString(undefined, {
    style: "currency",
    currency: "USD",
    currencyDisplay: "narrowSymbol",
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
}

const PRICE_FIELDS: { key: keyof Prices; label: Key; unit: Key }[] = [
  { key: "azure_stt_per_min", label: "price_azure_stt", unit: "price_per_min" },
  { key: "mistral_stt_per_min", label: "price_mistral_stt", unit: "price_per_min" },
  { key: "mistral_in", label: "price_mistral_in", unit: "price_per_m" },
  { key: "mistral_out", label: "price_mistral_out", unit: "price_per_m" },
  { key: "gemini_in", label: "price_gemini_in", unit: "price_per_m" },
  { key: "gemini_out", label: "price_gemini_out", unit: "price_per_m" },
  { key: "mistral_small_in", label: "price_mistral_small_in", unit: "price_per_m" },
  { key: "mistral_small_out", label: "price_mistral_small_out", unit: "price_per_m" },
];

/** Statistics card: what the dictations cost, and the prices used. */
export function CostCard({
  stats,
  settings,
  save,
}: {
  stats: Stats;
  settings: Settings;
  save: (s: Settings) => Promise<Settings>;
}) {
  const [open, setOpen] = useState(false);
  const p = settings.prices;
  const month = costOf(stats.usage_month, p);
  const total = costOf(stats.usage_total, p);
  const priced = stats.usage_total.priced;
  return (
    <section className="card">
      <div className="list-head">
        <h2>{t("cost_title")}</h2>
        <span className="hint">{t("cost_estimate")}</span>
      </div>
      {priced === 0 ? (
        <p className="muted">{t("cost_none")}</p>
      ) : (
        <div className="tiles">
          <Tile value={usd(month.total)} label={t("cost_month")} />
          <Tile value={usd(total.total)} label={t("cost_total")} hint={t("cost_counted", { n: priced })} />
          <Tile value={usd(total.total / priced)} label={t("cost_avg")} />
          <Tile value={usd(total.mistral)} label={t("cost_mistral")} hint={t("cost_others", { g: usd(total.gemini), a: usd(total.azure) })} />
        </div>
      )}
      <button className="link bulk-toggle" onClick={() => setOpen(!open)}>
        {open ? "▾" : "▸"} {t("price_title")}
      </button>
      {open && (
        <div className="prices">
          <p className="hint">{t("price_intro")}</p>
          {PRICE_FIELDS.map((f) => (
            <PriceInput
              key={f.key}
              label={t(f.label)}
              unit={t(f.unit)}
              value={p[f.key]}
              onChange={(v) => save({ ...settings, prices: { ...p, [f.key]: v } })}
            />
          ))}
        </div>
      )}
    </section>
  );
}

function Tile({ value, label, hint }: { value: string; label: string; hint?: string }) {
  return (
    <div className="tile">
      <div className="tile-value">{value}</div>
      <div className="tile-label">{label}</div>
      {hint && <div className="hint">{hint}</div>}
    </div>
  );
}

function PriceInput({ label, unit, value, onChange }: { label: string; unit: string; value: number; onChange: (v: number) => void }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const v = Number(text.replace(",", "."));
    if (Number.isFinite(v) && v >= 0 && v !== value) onChange(v);
    else setText(String(value));
  };
  return (
    <label className="price-row">
      <span>{label}</span>
      <span className="price-input">
        $
        <input
          value={text}
          inputMode="decimal"
          onChange={(e) => setText(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
        />
        <small className="hint">{unit}</small>
      </span>
    </label>
  );
}
