import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type HistoryItem, type Prices } from "./api";
import { costOf, usd } from "./Cost";
import { errorText, t, type Key } from "./i18n";

const PAGE = 100;

function dayLabel(ms: number): string {
  const d = new Date(ms);
  const today = new Date();
  const yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString()) return t("today");
  if (d.toDateString() === yesterday.toDateString()) return t("yesterday");
  return d.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long", year: "numeric" });
}

/** Past dictations grouped by day, with search and actions. */
export default function History({ historyOn, prices }: { historyOn: boolean; prices: Prices }) {
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [query, setQuery] = useState("");
  const [more, setMore] = useState(false);
  const [error, setError] = useState("");
  const queryRef = useRef("");

  const load = useCallback(async (q: string, before?: number) => {
    try {
      const page = await api.historyList(q, before);
      setItems((old) => (before ? [...old, ...page] : page));
      setMore(page.length === PAGE);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  useEffect(() => {
    queryRef.current = query;
    const timer = setTimeout(() => load(query), 200);
    return () => clearTimeout(timer);
  }, [query, load]);

  useEffect(() => {
    const un = listen("dictation-result", () => load(queryRef.current));
    const un2 = listen("data-changed", () => load(queryRef.current));
    return () => {
      un.then((f) => f());
      un2.then((f) => f());
    };
  }, [load]);

  const groups = useMemo(() => {
    const out: { label: string; items: HistoryItem[] }[] = [];
    for (const it of items) {
      const label = dayLabel(it.created_at);
      const last = out[out.length - 1];
      if (last && last.label === label) last.items.push(it);
      else out.push({ label, items: [it] });
    }
    return out;
  }, [items]);

  const remove = (id: string) => setItems((list) => list.filter((i) => i.id !== id));
  const replace = (id: string, text: string) =>
    setItems((list) => list.map((i) => (i.id === id ? { ...i, text } : i)));

  return (
    <section className="card">
      <div className="list-head">
        <h2>{t("history_title")}</h2>
        <input
          className="search-small"
          value={query}
          placeholder={t("history_search")}
          onChange={(e) => setQuery(e.target.value)}
        />
      </div>
      {!historyOn && <p className="hint">{t("history_off")}</p>}
      {error && <div className="error">{error}</div>}
      {items.length === 0 ? (
        <p className="muted">{query ? t("history_no_match") : t("recent_empty")}</p>
      ) : (
        groups.map((g) => (
          <div key={g.label} className="day-group">
            <div className="day-label">{g.label}</div>
            <ul className="entries">
              {g.items.map((it) => (
                <HistoryRow key={it.id} item={it} prices={prices} onDeleted={remove} onEdited={replace} />
              ))}
            </ul>
          </div>
        ))
      )}
      {more && (
        <button className="link" onClick={() => load(query, items[items.length - 1]?.created_at)}>
          {t("history_more")}
        </button>
      )}
    </section>
  );
}

function HistoryRow({
  item,
  prices,
  onDeleted,
  onEdited,
}: {
  item: HistoryItem;
  prices: Prices;
  onDeleted: (id: string) => void;
  onEdited: (id: string, text: string) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(item.text);
  const [suggest, setSuggest] = useState<string[]>([]);
  const [flash, setFlash] = useState("");

  const time = new Date(item.created_at).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  const note = (msg: string) => {
    setFlash(msg);
    setTimeout(() => setFlash(""), 1600);
  };

  async function save() {
    try {
      const words = await api.historyUpdate(item.id, draft);
      onEdited(item.id, draft.trim());
      setEditing(false);
      setSuggest(words);
    } catch (e) {
      note(errorText(e));
    }
  }

  async function addWord(w: string) {
    await api.dictAdd("term", w, "").catch(() => {});
    setSuggest((s) => s.filter((x) => x !== w));
    note(t("dict_word_added", { w }));
  }

  return (
    <li className="entry">
      <div className="entry-meta">
        <span>{time}</span>
        <span>{t(`cat_${item.category}` as Key)}</span>
        {item.app && <span>{item.app}</span>}
        <span>{t("words", { n: item.words })}</span>
        {item.language && <span>{item.language.toUpperCase()}</span>}
        {item.usage.priced > 0 && <span title={t("cost_estimate")}>{usd(costOf(item.usage, prices).total)}</span>}
      </div>
      {editing ? (
        <div className="entry-edit">
          <textarea value={draft} onChange={(e) => setDraft(e.target.value)} autoFocus />
          <div className="key-row">
            <button className="primary" onClick={save}>
              {t("dict_save")}
            </button>
            <button onClick={() => (setEditing(false), setDraft(item.text))}>{t("dict_cancel")}</button>
          </div>
        </div>
      ) : (
        <div className="entry-text">{item.text}</div>
      )}
      {!editing && (
        <div className="entry-actions">
          <button
            className="ghost"
            onClick={() => {
              navigator.clipboard.writeText(item.text);
              note(t("copied"));
            }}
          >
            {t("copy")}
          </button>
          <button
            className="ghost"
            title={t("paste_again_tip")}
            onClick={() => api.historyPaste(item.id).catch((e) => note(errorText(e)))}
          >
            {t("paste_again")}
          </button>
          <button className="ghost" onClick={() => setEditing(true)}>
            {t("dict_edit")}
          </button>
          <button
            className="ghost danger"
            onClick={async () => {
              await api.historyDelete(item.id).catch(() => {});
              onDeleted(item.id);
            }}
          >
            {t("dict_delete")}
          </button>
        </div>
      )}
      {suggest.length > 0 && (
        <div className="suggest">
          <span className="hint">{t("suggest_words")}</span>
          {suggest.map((w) => (
            <button key={w} className="chip" onClick={() => addWord(w)}>
              + {w}
            </button>
          ))}
          <button className="ghost" onClick={() => setSuggest([])}>
            ✕
          </button>
        </div>
      )}
      {flash && <div className="hint">{flash}</div>}
    </li>
  );
}
