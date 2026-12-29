import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type DictEntry } from "./api";
import { VoiceHelp } from "./components";
import { errorText, t } from "./i18n";

type Kind = DictEntry["kind"];

/** The user's dictionary: terms to spell right, and automatic replacements. */
export default function DictionaryPage({ voiceCommands }: { voiceCommands: boolean }) {
  const [entries, setEntries] = useState<DictEntry[]>([]);
  const [kind, setKind] = useState<Kind>("term");
  const [source, setSource] = useState("");
  const [target, setTarget] = useState("");
  const [query, setQuery] = useState("");
  const [bulkOpen, setBulkOpen] = useState(false);
  const [bulk, setBulk] = useState("");
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");

  const refresh = () => api.dictList().then(setEntries).catch((e) => setError(errorText(e)));
  useEffect(() => {
    refresh();
    // Words added on another PC (sync).
    const un = listen("data-changed", refresh);
    return () => {
      un.then((f) => f());
    };
  }, []);

  const canAdd = source.trim() !== "" && (kind === "term" || target.trim() !== "");

  async function add() {
    if (!canAdd) return;
    setError("");
    try {
      await api.dictAdd(kind, source, target);
      setSource("");
      setTarget("");
      refresh();
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function addBulk() {
    try {
      const n = await api.dictImport(bulk);
      setBulk("");
      setBulkOpen(false);
      setMessage(t("dict_bulk_done", { n }));
      setTimeout(() => setMessage(""), 2500);
      refresh();
    } catch (e) {
      setError(errorText(e));
    }
  }

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter((e) => e.source.toLowerCase().includes(q) || e.target.toLowerCase().includes(q));
  }, [entries, query]);

  return (
    <div className="page">
      <section className="card">
        <h1>{t("dict_title")}</h1>
        <p className="muted">{t("dict_intro")}</p>

        <div className="segmented">
          <button className={kind === "term" ? "on" : ""} onClick={() => setKind("term")}>
            {t("dict_term")}
          </button>
          <button className={kind === "replace" ? "on" : ""} onClick={() => setKind("replace")}>
            {t("dict_replace")}
          </button>
          <button className={kind === "snippet" ? "on" : ""} onClick={() => setKind("snippet")}>
            {t("dict_snippet")}
          </button>
        </div>
        {kind === "snippet" && <p className="hint">{t("dict_snippet_hint")}</p>}
        <div className="key-row">
          <input
            value={source}
            placeholder={kind === "term" ? t("dict_term_ph") : kind === "snippet" ? t("dict_snippet_from_ph") : t("dict_from_ph")}
            onChange={(e) => setSource(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && add()}
          />
          {kind === "replace" && (
            <input
              value={target}
              placeholder={t("dict_to_ph")}
              onChange={(e) => setTarget(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && add()}
            />
          )}
          {kind === "snippet" && (
            <textarea
              className="snippet-text"
              value={target}
              rows={3}
              placeholder={t("dict_snippet_to_ph")}
              onChange={(e) => setTarget(e.target.value)}
            />
          )}
          <button className="primary" disabled={!canAdd} onClick={add}>
            {t("dict_add")}
          </button>
        </div>
        {error && <div className="error">{error}</div>}

        <button className="link bulk-toggle" onClick={() => setBulkOpen(!bulkOpen)}>
          {bulkOpen ? "▾" : "▸"} {t("dict_bulk")}
        </button>
        {bulkOpen && (
          <div className="bulk">
            <textarea value={bulk} placeholder={t("dict_bulk_ph")} onChange={(e) => setBulk(e.target.value)} />
            <button className="primary" disabled={!bulk.trim()} onClick={addBulk}>
              {t("dict_bulk_add")}
            </button>
          </div>
        )}
        {message && <div className="hint">{message}</div>}
      </section>

      <section className="card">
        <div className="list-head">
          <h2>{t("dict_count", { n: entries.length })}</h2>
          {entries.length > 8 && (
            <input className="search-small" value={query} placeholder={t("dict_search")} onChange={(e) => setQuery(e.target.value)} />
          )}
        </div>
        {entries.length === 0 ? (
          <p className="muted">{t("dict_empty")}</p>
        ) : (
          <ul className="dict-list">
            {shown.map((e) => (
              <DictRow key={e.id} entry={e} onChange={refresh} />
            ))}
          </ul>
        )}
      </section>

      <section className="card">
        <h2>{t("dict_commands_title")}</h2>
        {voiceCommands ? (
          <>
            <p className="muted">{t("dict_commands_intro")}</p>
            <VoiceHelp />
          </>
        ) : (
          <p className="muted">{t("dict_commands_off")}</p>
        )}
      </section>
    </div>
  );
}

function DictRow({ entry, onChange }: { entry: DictEntry; onChange: () => void }) {
  const [editing, setEditing] = useState(false);
  const [source, setSource] = useState(entry.source);
  const [target, setTarget] = useState(entry.target);

  async function save() {
    const kind: Kind = !target.trim() ? "term" : entry.kind === "snippet" ? "snippet" : "replace";
    await api.dictUpdate(entry.id, kind, source, target).catch(() => {});
    setEditing(false);
    onChange();
  }

  if (editing) {
    return (
      <li className="dict-row editing">
        <input value={source} onChange={(e) => setSource(e.target.value)} onKeyDown={(e) => e.key === "Enter" && save()} />
        <span className="muted">{t("dict_replaced_by")}</span>
        {entry.kind === "snippet" ? (
          <textarea className="snippet-text" value={target} rows={3} onChange={(e) => setTarget(e.target.value)} />
        ) : (
          <input
            value={target}
            placeholder={t("dict_to_ph")}
            onChange={(e) => setTarget(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && save()}
          />
        )}
        <button className="primary" onClick={save}>
          {t("dict_save")}
        </button>
        <button onClick={() => setEditing(false)}>{t("dict_cancel")}</button>
      </li>
    );
  }
  return (
    <li className="dict-row">
      <span className="dict-word">{entry.source}</span>
      {entry.kind === "replace" && (
        <>
          <span className="muted">{t("dict_replaced_by")}</span>
          <span className="dict-word">{entry.target}</span>
        </>
      )}
      {entry.kind === "snippet" && (
        <>
          <span className="muted">{t("dict_replaced_by")}</span>
          <span className="dict-snippet" title={entry.target}>
            {entry.target.split("\n")[0]}
            {entry.target.includes("\n") ? " …" : ""}
          </span>
        </>
      )}
      <span className="spacer" />
      <button className="ghost" onClick={() => setEditing(true)}>
        {t("dict_edit")}
      </button>
      <button
        className="ghost danger"
        onClick={async () => {
          await api.dictDelete(entry.id).catch(() => {});
          onChange();
        }}
      >
        {t("dict_delete")}
      </button>
    </li>
  );
}
