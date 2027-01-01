import { t, type Key } from "./i18n";

export type Page = "home" | "insights" | "dictionary" | "styles" | "correction" | "settings";

/** Drawn with the color of the text, 24 x 24. */
const ICONS: Record<Page | "search", string> = {
  home: "M3 10.8 12 3.5l9 7.3M5.5 9v11h13V9M10 20v-5.5h4V20",
  insights: "M4 20h16M7 16.5V11M12 16.5V5M17 16.5V8.5",
  dictionary: "M12 6.5C10 5 7 4.5 3.5 4.8v13.7c3.5-.3 6.5.2 8.5 1.7 2-1.5 5-2 8.5-1.7V4.8C17 4.5 14 5 12 6.5zM12 6.5v13.7",
  styles: "M14.5 5.5l4 4M4 20l1-5L16 4a1.8 1.8 0 0 1 2.6 0l1.4 1.4a1.8 1.8 0 0 1 0 2.6L9 19z",
  correction: "M3 15 7 5h.5l4 10M4.3 12h6M12.5 17.5l3 3 6-7",
  search: "M10.5 4a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM15.3 15.3 20.5 20.5",
  settings: "M4 7h9M18 7h2M4 17h2M11 17h9M15.5 4.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5zM8.5 14.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5z",
};

export function Icon({ name }: { name: keyof typeof ICONS }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d={ICONS[name]} />
    </svg>
  );
}

/** A setting: where it is, its name on the page, and the texts that explain it. */
interface Entry {
  page: Page;
  /** The title of its card. */
  section: Key;
  title: Key;
  more: Key[];
}

const card = (page: Page, section: Key, more: Key[], settings: [Key, ...Key[]][] = []): Entry[] => [
  { page, section, title: section, more },
  ...settings.map(([title, ...m]) => ({ page, section, title, more: m })),
];

/** A new setting is added here too. The names are those shown on the pages, in the order of the pages. */
const ENTRIES: Entry[] = [
  ...card("home", "try_title", []),
  ...card("home", "history_title", ["history_search"]),
  ...card("insights", "nav_insights", ["stat_words", "stat_wpm", "stat_saved", "stat_corrections"], [["stat_activity"], ["stat_by_category"]]),
  ...card("insights", "cost_title", ["cost_estimate", "cost_month"], [["price_title", "price_intro"]]),
  ...card("dictionary", "dict_title", ["dict_intro"], [["dict_term"], ["dict_replace"], ["dict_snippet", "dict_snippet_hint"], ["dict_bulk"]]),
  ...card("dictionary", "dict_commands_title", ["dict_commands_intro"]),
  ...card("styles", "styles_title", ["styles_intro"], [["style"], ["level"], ["instr_title", "instr_hint"]]),
  ...card("styles", "apps_title", ["apps_intro"]),
  ...card("correction", "correction_title", ["correction_intro"], [["field_text_opt", "field_text_hint"], ["sentence_opt", "sentence_hint"]]),
  ...card("correction", "correct_now_title", ["correct_now_intro", "correct_now_hint"]),
  ...card("settings", "s_activation", [], [
    ["trigger", "trigger_hint", "custom_shortcut"],
    ["hold_time", "hold_hint"],
    ["hands_free_opt", "hands_free_hint"],
    ["quiet_playback_opt", "quiet_playback_hint"],
    ["dictation_sounds_opt", "dictation_sounds_hint"],
    ["insert_effect_opt", "insert_effect_hint"],
  ]),
  ...card("settings", "s_button", [], [
    ["floating_opt", "floating_hint"],
    ["button_size"],
    ["button_opacity", "button_opacity_hint"],
    ["button_recenter"],
  ]),
  ...card("settings", "s_dictation", [], [
    ["dict_lang"],
    ["fav_langs", "fav_langs_hint"],
    ["voice_commands_opt", "voice_commands_hint"],
    ["learn_words_opt", "learn_words_hint"],
  ]),
  ...card("settings", "s_microphone", ["mic_hint", "mic_test"]),
  ...card("settings", "s_providers", [], [["provider_azure", "provider_azure_hint", "key_get"], ["provider_mistral", "key_get"], ["provider_gemini", "key_get"]]),
  ...card("settings", "s_engines", ["engines_intro"], [["engines_stt"], ["engines_rewrite", "engines_rewrite_hint"]]),
  ...card("settings", "s_offline", ["offline_intro"]),
  ...card("settings", "s_general", [], [["ui_language"], ["appearance", "app_auto", "app_light", "app_dark"], ["autostart"]]),
  ...card("settings", "s_privacy", ["privacy"], [["history_keep", "history_keep_hint"], ["history_clear"]]),
  ...card("settings", "s_sync", ["sync_intro"]),
  ...card("settings", "s_about", [], [["upd_check"]]),
];

const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const split = (s: string) => plain(s).split(/[^\p{L}\p{N}]+/u).filter(Boolean);

/**
 * Every word of the query starts a word of the setting, without capitals or
 * accents; those found in its name come first. Japanese has no spaces between
 * words: there, a word may be found anywhere.
 */
export function findSettings(query: string): Entry[] {
  const words = split(query);
  if (words.length === 0) return [];
  const has = (text: string, w: string) => (/^[\p{sc=Latn}\p{N}]+$/u.test(w) ? split(text).some((x) => x.startsWith(w)) : plain(text).includes(w));
  return ENTRIES.map((e) => {
    const title = t(e.title);
    const own = [title, ...e.more.map((k) => t(k))].join(" ");
    const all = `${own} ${t(e.section)} ${t(`nav_${e.page}` as Key)}`;
    // The name of its card or page alone is not enough: the card is found by it.
    const found = words.every((w) => has(all, w)) && words.some((w) => has(own, w));
    return { e, rank: found ? 1 + words.filter((w) => has(title, w)).length : 0 };
  })
    .filter((r) => r.rank > 0)
    .sort((a, b) => b.rank - a.rank)
    .map((r) => r.e);
}

/** Scrolls to a setting of the page just shown, and lights it for a moment. */
export function reveal(e: Entry, tries = 20) {
  const page = document.querySelector(".content");
  const nodes = [...(page?.querySelectorAll<HTMLElement>("h1, h2, h3, h4, span, button, summary, .key-name, .engine-title, label") ?? [])];
  const named = (from: number, key: Key) => nodes.findIndex((n, i) => i >= from && n.textContent!.replace(/^[▸▾+\s]+/, "").startsWith(t(key)));
  const section = named(0, e.section);
  // A page that is still being read shows its cards a little later.
  if (section < 0) {
    if (tries > 0) setTimeout(() => reveal(e, tries - 1), 50);
    return;
  }
  // Hidden at the moment, such as the size of a button turned off: its card.
  const i = e.title === e.section ? section : named(section + 1, e.title);
  const target = nodes[i < 0 ? section : i];
  target.scrollIntoView({ block: i < 0 || i === section ? "start" : "center" });
  target.classList.remove("revealed");
  void target.offsetWidth;
  target.classList.add("revealed");
  setTimeout(() => target.classList.remove("revealed"), 2000);
}

export function SearchResults({ query, open }: { query: string; open: (e: Entry) => void }) {
  const found = findSettings(query);
  return (
    <div className="page">
      <section className="card">
        {found.length === 0 && <p className="muted">{t("find_none")}</p>}
        <div className="found-list">
          {found.map((e) => (
            <button key={`${e.section}/${e.title}`} className="found" onClick={() => open(e)}>
              <Icon name={e.page} />
              <span>
                {t(e.title)}
                <small>
                  {[...new Set([t(`nav_${e.page}` as Key), t(e.section)])].filter((s) => s !== t(e.title)).join(" · ")}
                </small>
              </span>
            </button>
          ))}
        </div>
      </section>
    </div>
  );
}
