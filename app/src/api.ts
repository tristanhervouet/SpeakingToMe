import { invoke } from "@tauri-apps/api/core";

export interface CategoryStyle {
  style: string;
  level: string;
  /** Read the text already in the field so the dictation fits in. */
  use_field_text?: boolean;
  rewrite_sentence?: boolean;
  instructions?: string;
}

export const CATEGORIES = ["email", "messaging", "ai", "document", "other"] as const;
export type Category = (typeof CATEGORIES)[number];

export interface DictEntry {
  id: string;
  kind: "term" | "replace" | "snippet";
  source: string;
  target: string;
}

export interface AppRule {
  exe: string;
  category: string;
  detected: string;
  is_browser: boolean;
  last_used: number;
}

export interface Shortcut {
  vk: number;
  ctrl: boolean;
  shift: boolean;
  alt: boolean;
  win: boolean;
  key_name: string;
}

export interface Prices {
  azure_stt_per_min: number;
  mistral_stt_per_min: number;
  mistral_in: number;
  mistral_out: number;
  gemini_in: number;
  gemini_out: number;
  mistral_small_in: number;
  mistral_small_out: number;
}

/** What the voice services consumed (see history.rs). */
export interface Usage {
  priced: number;
  mistral_audio_ms: number;
  mistral_in: number;
  mistral_out: number;
  gemini_in: number;
  gemini_out: number;
  mistral_small_in: number;
  mistral_small_out: number;
  azure_audio_ms?: number;
}

export interface Settings {
  language: string;
  appearance: string;
  microphone: string;
  trigger: string;
  correct_shortcut?: Shortcut | null;
  custom_shortcut: Shortcut | null;
  hold_ms: number;
  dictation_language: string;
  favorite_languages: string[];
  style: string;
  level: string;
  styles: Record<string, CategoryStyle>;
  autostart: boolean;
  onboarded: boolean;
  hands_free: boolean;
  quiet_playback: boolean;
  dictation_sounds: boolean;
  insert_effect: boolean;
  voice_commands: boolean;
  learn_words: boolean;
  floating_button: boolean;
  button_size: string;
  button_opacity: number;
  button_position: [number, number] | null;
  history: string;
  prices: Prices;
  /** Speech engines in the order they are tried (see STT_ENGINES). */
  stt_order: string[];
  /** Rewrite models in the order they are tried (see REWRITE_ENGINES). */
  rewrite_order: string[];
  /** Engines turned off: "stt:voxtral", "rewrite:gemini"... */
  engines_off: string[];
}

export const STT_ENGINES = ["mai", "voxtral", "gemini"] as const;
export const REWRITE_ENGINES = ["mistral", "gemini"] as const;

export interface KeyStatus {
  mistral: boolean;
  gemini: boolean;
  /** Regions with an Azure Speech key. */
  azure: string[];
}

/** At least one service can be used. */
export const hasAnyKey = (k: KeyStatus) => k.mistral || k.gemini || k.azure.length > 0;

export interface Microphones {
  devices: string[];
  default: string | null;
}

export interface AppInfo {
  version: string;
  /** Model behind each engine: "stt:mai", "rewrite:gemini"... */
  models: Record<string, string>;
}

export interface DictationState {
  state: "idle" | "listening" | "handsfree" | "processing" | "correcting" | "error" | "info";
  message: string;
}

export interface SyncStatus {
  enabled: boolean;
  dir: string;
  last_sync: number;
  error: string;
  devices: number;
  busy: boolean;
}

export interface DirSuggestion {
  label: string;
  path: string;
}

export interface HistoryItem {
  id: string;
  created_at: number;
  app: string | null;
  category: string;
  language: string | null;
  text: string;
  audio_ms: number;
  words: number;
  total_ms: number;
  usage: Usage;
}

export interface Stats {
  dictations: number;
  words: number;
  audio_ms: number;
  corrections: number;
  wpm: number;
  minutes_saved: number;
  words_this_week: number;
  current_streak: number;
  best_streak: number;
  by_category: [string, number][];
  days: [string, number][];
  usage_total: Usage;
  usage_month: Usage;
}

export interface DictationResult {
  id: string | null;
  app: string | null;
  category: string;
  text: string;
  raw: string;
  language: string | null;
  audio_ms: number;
  total_ms: number;
  pipeline: string;
}

export type Provider = "mistral" | "gemini" | "azure";

/** A language for offline dictation (Settings). */
export interface OfflineLanguage {
  lang: string;
  installed: boolean;
  /** Bytes to download (0 once installed). */
  size: number;
  /** The other languages in the same file. */
  shared: string[];
}

export interface OfflineProgress {
  lang: string;
  done: number;
  total: number;
}

export const api = {
  /** The windows can load before the app state is ready: retry until it answers. */
  getSettings: async (): Promise<Settings> => {
    for (let attempt = 0; ; attempt++) {
      try {
        return await invoke<Settings>("get_settings");
      } catch (e) {
        if (attempt >= 50) throw e;
        await new Promise((r) => setTimeout(r, 100));
      }
    }
  },
  setSettings: (settings: Settings) => invoke<Settings>("set_settings", { settings }),
  keyStatus: () => invoke<KeyStatus>("key_status"),
  setApiKey: (provider: Provider, key: string) => invoke<void>("set_api_key", { provider, key }),
  /** `provider` is "mistral", "gemini" or "azure:<region>". */
  removeApiKey: (provider: string) => invoke<void>("remove_api_key", { provider }),
  listMicrophones: () => invoke<Microphones>("list_microphones"),
  micTestStart: (microphone: string) => invoke<string>("mic_test_start", { microphone }),
  micTestStop: () => invoke<void>("mic_test_stop"),
  appInfo: () => invoke<AppInfo>("app_info"),
  toggleDictation: () => invoke<void>("toggle_dictation"),
  pillState: () => invoke<DictationState>("pill_state"),
  pillAnswer: (n: number) => invoke<void>("pill_answer", { n }),
  proposalReady: (height: number) => invoke<void>("proposal_ready", { height }),
  proposalAnswer: (apply: boolean) => invoke<void>("proposal_answer", { apply }),
  pillBox: (x: number, y: number, width: number, height: number) => invoke<void>("pill_box", { x, y, width, height }),
  menuSize: (width: number, height: number) => invoke<void>("menu_size", { width, height }),
  micInUse: () => invoke<string | null>("mic_in_use"),
  selectMicrophone: (microphone: string) => invoke<void>("select_microphone", { microphone }),
  cycleLanguage: () => invoke<string>("cycle_language"),
  captureShortcut: () => invoke<Shortcut | null>("capture_shortcut"),
  resetButtonPosition: () => invoke<void>("reset_button_position"),
  dictList: () => invoke<DictEntry[]>("dict_list"),
  dictAdd: (kind: string, source: string, target: string) => invoke<boolean>("dict_add", { kind, source, target }),
  dictImport: (text: string) => invoke<number>("dict_import", { text }),
  dictUpdate: (id: string, kind: string, source: string, target: string) =>
    invoke<boolean>("dict_update", { id, kind, source, target }),
  dictDelete: (id: string) => invoke<void>("dict_delete", { id }),
  appsList: () => invoke<AppRule[]>("apps_list"),
  historyList: (query: string, before?: number) => invoke<HistoryItem[]>("history_list", { query, before: before ?? null }),
  historyUpdate: (id: string, text: string) => invoke<string[]>("history_update", { id, text }),
  historyDelete: (id: string) => invoke<void>("history_delete", { id }),
  historyClear: () => invoke<void>("history_clear"),
  historyPaste: (id: string) => invoke<void>("history_paste", { id }),
  stats: () => invoke<Stats>("stats"),
  syncStatus: () => invoke<SyncStatus>("sync_status"),
  syncEnable: (dir: string, passphrase: string) => invoke<void>("sync_enable", { dir, passphrase }),
  syncDisable: () => invoke<void>("sync_disable"),
  syncNow: () => invoke<void>("sync_now"),
  suggestSyncDirs: () => invoke<DirSuggestion[]>("suggest_sync_dirs"),
  offlineLanguages: () => invoke<OfflineLanguage[]>("offline_languages"),
  offlineDownload: (lang: string) => invoke<void>("offline_download", { lang }),
  offlineRemove: (lang: string) => invoke<void>("offline_remove", { lang }),
  appSetCategory: (exe: string, category: string) => invoke<void>("app_set_category", { exe, category }),
};

export const KEY_URLS: Record<Provider, string> = {
  mistral: "https://console.mistral.ai/api-keys",
  gemini: "https://aistudio.google.com/app/apikey",
  azure: "https://portal.azure.com/#create/Microsoft.CognitiveServicesAIFoundry",
};

export function applyTheme(appearance: string) {
  const root = document.documentElement;
  if (appearance === "light" || appearance === "dark") root.dataset.theme = appearance;
  else delete root.dataset.theme;
}
