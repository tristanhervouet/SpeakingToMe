import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type Settings, type Stats } from "./api";
import { CostCard } from "./Cost";
import { errorText, t, type Key } from "./i18n";

const fmt = (n: number, digits = 0) =>
  n.toLocaleString(undefined, { maximumFractionDigits: digits, minimumFractionDigits: digits });

function duration(minutes: number): string {
  if (minutes < 60) return t("minutes_n", { n: fmt(minutes) });
  return t("hours_n", { n: fmt(minutes / 60, 1) });
}

function isoDay(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

export function useStats() {
  const [stats, setStats] = useState<Stats | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    const load = () => api.stats().then(setStats).catch((e) => setError(errorText(e)));
    load();
    const un = listen("dictation-result", load);
    const un2 = listen("data-changed", load);
    return () => {
      un.then((f) => f());
      un2.then((f) => f());
    };
  }, []);
  return { stats, error };
}

/** The four numbers shown on the home page. */
export function StatStrip() {
  const { stats } = useStats();
  if (!stats || stats.dictations === 0) return null;
  return (
    <div className="stat-strip">
      <Tile value={duration(stats.minutes_saved)} label={t("stat_saved")} />
      <Tile value={fmt(stats.words_this_week)} label={t("stat_week")} />
      <Tile value={fmt(stats.wpm)} label={t("stat_wpm")} />
      <Tile value={`${stats.current_streak} 🔥`} label={t("stat_streak")} />
    </div>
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

/** Statistics page. */
export default function Insights({ settings, save }: { settings: Settings; save: (s: Settings) => Promise<Settings> }) {
  const { stats, error } = useStats();
  if (error) return <div className="page"><div className="error">{error}</div></div>;
  if (!stats) return <div className="page" />;
  if (stats.dictations === 0) {
    return (
      <div className="page">
        <section className="card">
          <h1>{t("nav_insights")}</h1>
          <p className="muted">{t("stats_empty")}</p>
        </section>
      </div>
    );
  }
  const total = stats.by_category.reduce((s, [, w]) => s + w, 0) || 1;
  return (
    <div className="page">
      <section className="card">
        <h1>{t("nav_insights")}</h1>
        <div className="tiles">
          <Tile value={fmt(stats.words)} label={t("stat_words")} hint={t("stat_dictations", { n: fmt(stats.dictations) })} />
          <Tile value={fmt(stats.wpm)} label={t("stat_wpm")} hint={t("stat_wpm_hint")} />
          <Tile value={duration(stats.minutes_saved)} label={t("stat_saved")} hint={t("stat_saved_hint")} />
          <Tile value={fmt(stats.corrections)} label={t("stat_corrections")} hint={t("stat_corrections_hint")} />
        </div>
      </section>

      <section className="card">
        <div className="list-head">
          <h2>{t("stat_activity")}</h2>
          <span className="hint">
            {t("stat_streak_now", { n: stats.current_streak })} · {t("stat_streak_best", { n: stats.best_streak })}
          </span>
        </div>
        <Heatmap days={stats.days} />
      </section>

      <section className="card">
        <h2>{t("stat_by_category")}</h2>
        <ul className="cat-bars">
          {stats.by_category.map(([cat, words]) => (
            <li key={cat}>
              <span className="bar-label">{t(`cat_${cat}` as Key)}</span>
              <span className="bar">
                <span style={{ width: `${(words / total) * 100}%` }} />
              </span>
              <span className="bar-value">{fmt((words / total) * 100)} %</span>
            </li>
          ))}
        </ul>
      </section>

      <CostCard stats={stats} settings={settings} save={save} />
    </div>
  );
}

/** One square per day over the last 53 weeks, darker with more words. */
function Heatmap({ days }: { days: [string, number][] }) {
  const { weeks, months, max } = useMemo(() => {
    const words = new Map(days);
    const today = new Date();
    const start = new Date(today);
    // Start on the Monday 52 weeks ago.
    start.setDate(today.getDate() - 7 * 52 - ((today.getDay() + 6) % 7));
    const weeks: { day: string; words: number; future: boolean }[][] = [];
    const months: { col: number; label: string }[] = [];
    const d = new Date(start);
    let lastMonth = -1;
    for (let col = 0; d <= today; col++) {
      const week = [];
      for (let row = 0; row < 7; row++) {
        const key = isoDay(d);
        if (row === 0 && d.getMonth() !== lastMonth) {
          lastMonth = d.getMonth();
          months.push({ col, label: d.toLocaleDateString(undefined, { month: "short" }) });
        }
        week.push({ day: key, words: words.get(key) ?? 0, future: d > today });
        d.setDate(d.getDate() + 1);
      }
      weeks.push(week);
    }
    return { weeks, months, max: Math.max(1, ...days.map(([, w]) => w)) };
  }, [days]);

  const level = (w: number) => (w === 0 ? 0 : Math.min(4, Math.ceil((w / max) * 4)));
  return (
    <div className="heatmap">
      <div className="heat-months" style={{ gridTemplateColumns: `repeat(${weeks.length}, 1fr)` }}>
        {months.map((m) => (
          <span key={m.col} style={{ gridColumn: m.col + 1 }}>
            {m.label}
          </span>
        ))}
      </div>
      <div className="heat-grid" style={{ gridTemplateColumns: `repeat(${weeks.length}, 1fr)` }}>
        {weeks.map((week, c) =>
          week.map((cell, r) => (
            <span
              key={cell.day}
              className={`heat l${cell.future ? "x" : level(cell.words)}`}
              style={{ gridColumn: c + 1, gridRow: r + 1 }}
              title={cell.future ? "" : `${new Date(cell.day).toLocaleDateString()} · ${t("words", { n: cell.words })}`}
            />
          )),
        )}
      </div>
    </div>
  );
}
