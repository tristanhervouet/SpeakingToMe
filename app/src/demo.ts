// Demo data for the README screenshots, loaded only by the Vite dev server
// with ?demo in the URL (see main.tsx). It replaces the Tauri backend so the
// pages can be shown in a plain browser with made-up content.
//
// ?demo&page=2&lang=fr&theme=dark : opens the 3rd page, in French, dark.

const q = new URLSearchParams(location.search);
const DAY = 86_400_000;
const now = Date.now();
const iso = (d: Date) =>
  `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

const styles = {
  email: { style: "formal", level: "clean", instructions: "Vouvoyer, signer « Claire », pas de points d'exclamation." },
  messaging: { style: "casual", level: "clean" },
  ai: { style: "casual", level: "clean" },
  document: { style: "formal", level: "clean" },
  other: { style: "formal", level: "clean" },
};

const settings = {
  language: q.get("lang") ?? "en",
  appearance: q.get("theme") ?? "light",
  microphone: "",
  trigger: "lctrl",
  custom_shortcut: null,
  correct_shortcut: { vk: 0x43, ctrl: true, shift: true, alt: false, win: false, key_name: "C" },
  hold_ms: 300,
  dictation_language: "auto",
  favorite_languages: ["auto", "fr", "en"],
  style: "formal",
  level: "clean",
  styles,
  autostart: true,
  onboarded: true,
  hands_free: true,
  quiet_playback: true,
  dictation_sounds: false,
  insert_effect: true,
  voice_commands: true,
  floating_button: true,
  button_size: "medium",
  button_opacity: 50,
  button_position: null,
  history: "forever",
  stt_order: ["mai", "voxtral", "gemini"],
  rewrite_order: ["mistral", "gemini"],
  engines_off: [],
  prices: {
    azure_stt_per_min: 0.006,
    mistral_stt_per_min: 0.0035,
    mistral_in: 1.5,
    mistral_out: 7.5,
    gemini_in: 0.75,
    gemini_out: 3.75,
    mistral_small_in: 0.15,
    mistral_small_out: 0.6,
  },
};

/** Consumption of `n` dictations of about 10 s through Mistral. */
const usage = (n: number, gemini = 0) => ({
  priced: n + gemini,
  mistral_audio_ms: n * 10_000,
  mistral_in: n * 900,
  mistral_out: n * 60,
  gemini_in: gemini * 1200,
  gemini_out: gemini * 70,
  mistral_small_in: n * 40,
  mistral_small_out: n * 3,
});

const fr = settings.language === "fr";
const historyItems = (
  fr
    ? [
        ["Outlook", "email", "fr", "Bonjour Claire,\n\nMerci pour votre retour. Je vous envoie la version corrigée du devis d'ici jeudi.\n\nBien cordialement,"],
        ["Slack", "messaging", "fr", "Je regarde ça cet après-midi et je te redis 👍"],
        ["Claude", "ai", "en", "Refactor the sync module so that each device writes its own file, and add a test with two devices."],
        ["Word", "document", "fr", "La réunion de lancement aura lieu le 12 janvier à 10 h, en salle Mistral."],
      ]
    : [
        ["Outlook", "email", "en", "Hi Claire,\n\nThanks for your feedback. I'll send you the revised quote by Thursday.\n\nBest regards,"],
        ["Slack", "messaging", "en", "I'll look at it this afternoon and get back to you 👍"],
        ["Claude", "ai", "en", "Refactor the sync module so that each device writes its own file, and add a test with two devices."],
        ["Word", "document", "fr", "La réunion de lancement aura lieu le 12 janvier à 10 h, en salle Mistral."],
      ]
).map(([app, category, language, text], i) => ({
  id: String(i),
  created_at: now - i * 47 * 60_000 - (i > 2 ? DAY : 0),
  app,
  category,
  language,
  text,
  audio_ms: 6000,
  words: text.split(/\s+/).length,
  total_ms: 900,
  usage: usage(1),
}));

// A year of activity, busier on weekdays.
let seed = 7;
const rand = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
const days: [string, number][] = [];
for (let i = 330; i >= 0; i--) {
  const d = new Date(now - i * DAY);
  const weekend = d.getDay() === 0 || d.getDay() === 6;
  if (rand() < (weekend ? 0.75 : 0.12)) continue;
  days.push([iso(d), Math.round(rand() * (weekend ? 300 : 1400)) + 80]);
}

const stats = {
  dictations: 2184,
  words: 96_412,
  audio_ms: 41_000_000,
  corrections: 38,
  wpm: 141,
  minutes_saved: 1290,
  words_this_week: 4310,
  current_streak: 12,
  best_streak: 34,
  by_category: [
    ["email", 38_200],
    ["ai", 27_400],
    ["messaging", 19_800],
    ["document", 8_900],
    ["other", 2_112],
  ],
  days,
  usage_total: usage(2150, 34),
  usage_month: usage(212, 3),
};

const apps = [
  ["outlook.exe", "email", "email", false],
  ["slack.exe", "messaging", "messaging", false],
  ["chrome.exe", "ai", "ai", true],
  ["Code.exe", "ai", "ai", false],
  ["WINWORD.EXE", "document", "document", false],
].map(([exe, category, detected, is_browser], i) => ({ exe, category, detected, is_browser, last_used: now - i * 3_600_000 }));

const dictionary = [
  ["term", "Speaking To Me", ""],
  ["term", "Voxtral", ""],
  ["term", "Tauri", ""],
  ["replace", "btw", "by the way"],
  ["replace", "my email", "claire.martin@example.com"],
].map(([kind, source, target], i) => ({ id: String(i), kind, source, target }));

const answers: Record<string, unknown> = {
  get_settings: settings,
  set_settings: settings,
  key_status: { mistral: true, gemini: true, azure: ["swedencentral", "southeastasia"] },
  list_microphones: { devices: ["Microphone (USB Audio)"], default: "Microphone (USB Audio)" },
  app_info: {
    version: "1.2.0",
    models: {
      "stt:mai": "MAI-Transcribe-2.5",
      "stt:voxtral": "voxtral-mini-transcribe-3-1",
      "stt:gemini": "gemini-flash-latest",
      "rewrite:mistral": "mistral-medium-latest",
      "rewrite:gemini": "gemini-flash-latest",
    },
  },
  dict_list: dictionary,
  apps_list: apps,
  history_list: historyItems,
  stats,
  sync_status: { enabled: true, dir: "C:\\Users\\Claire\\OneDrive\\SpeakingToMe-Sync", last_sync: now - 60_000, error: "", devices: 1, busy: false },
  suggest_sync_dirs: [],
  offline_languages: [
    { lang: "fr", installed: true, size: 0, shared: ["de"] },
    { lang: "de", installed: true, size: 0, shared: ["fr"] },
    { lang: "en", installed: false, size: 32_201_841, shared: ["es", "it", "pt"] },
    { lang: "es", installed: false, size: 32_201_841, shared: ["en", "it", "pt"] },
    { lang: "it", installed: false, size: 32_201_841, shared: ["en", "es", "pt"] },
    { lang: "pt", installed: false, size: 32_201_841, shared: ["en", "es", "it"] },
    { lang: "nl", installed: false, size: 38_278_216, shared: [] },
    { lang: "pl", installed: false, size: 31_813_763, shared: [] },
    { lang: "ja", installed: false, size: 38_764_152, shared: [] },
    { lang: "zh", installed: false, size: 37_248_428, shared: [] },
    { lang: "ar", installed: false, size: 31_288_180, shared: [] },
  ],
  "plugin:updater|check": null,
};

let callbacks = 0;
(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
  transformCallback: () => ++callbacks,
  unregisterCallback: () => {},
  convertFileSrc: (p: string) => p,
  invoke: async (cmd: string, args?: { settings?: unknown }) => {
    if (cmd === "plugin:event|listen") return ++callbacks;
    // Keep what the page saves, so switches and lists can be tried.
    if (cmd === "set_settings" && args?.settings) answers.get_settings = answers.set_settings = args.settings;
    return cmd in answers ? answers[cmd] : null;
  },
};
(window as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
  unregisterListener: () => {},
};

// Opens the requested page once the app has rendered.
const page = Number(q.get("page") ?? 0);
if (page > 0) {
  const open = () => {
    const b = document.querySelectorAll<HTMLButtonElement>(".sidebar nav button")[page];
    if (b) b.click();
    else setTimeout(open, 50);
  };
  open();
}
export {};
