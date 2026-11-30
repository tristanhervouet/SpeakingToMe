// Interface texts. To add a language: copy the `en` block, translate it and add
// it to LANGUAGES. Missing keys fall back to English.

const en = {
  app_name: "Speaking To Me",
  nav_home: "Home",
  nav_settings: "Settings",
  nav_dictionary: "Dictionary",
  nav_styles: "Styles",
  soon: "Soon: history and statistics",

  // Dictionary
  dict_title: "Dictionary",
  dict_intro:
    "Words the voice service must recognise and spell your way (names, brands, jargon), and automatic replacements.",
  dict_term: "Word or name",
  dict_replace: "Replacement",
  dict_term_ph: "e.g. WinPaste, Tristan Hervouet",
  dict_from_ph: "When I say… (e.g. btw)",
  dict_to_ph: "write… (e.g. by the way)",
  dict_add: "Add",
  dict_search: "Search",
  dict_empty: "No words yet. Add the names and terms that are often misspelled.",
  dict_count: "{n} entries",
  dict_bulk: "Add several at once",
  dict_bulk_ph: "One per line. Use  a -> b  for a replacement.",
  dict_bulk_add: "Add these lines",
  dict_bulk_done: "{n} entries added",
  dict_edit: "Edit",
  dict_save: "Save",
  dict_cancel: "Cancel",
  dict_delete: "Delete",
  dict_replaced_by: "→",

  // Styles
  styles_title: "Styles by app",
  styles_intro:
    "Speaking To Me recognises the app you dictate into and adapts the text: paragraphs for an email, a short block for a chat message, exact terms for an AI prompt.",
  short_formal: "Formal",
  short_casual: "Casual",
  "short_very-casual": "Very casual",
  short_raw: "None",
  short_clean: "Clean",
  short_rewrite: "Rewrite",
  cat_email: "Email",
  cat_email_ex: "Outlook, Gmail, Thunderbird…",
  cat_messaging: "Messages",
  cat_messaging_ex: "Teams, Slack, WhatsApp, Discord…",
  cat_ai: "AI prompts and code",
  cat_ai_ex: "ChatGPT, Claude, Gemini, VS Code, terminal…",
  cat_document: "Documents",
  cat_document_ex: "Word, Google Docs, Notion, Notepad…",
  cat_other: "Everything else",
  cat_other_ex: "All other apps and websites",
  apps_title: "Your apps",
  apps_intro: "Apps you dictated into. Change a category if the automatic choice is wrong.",
  apps_empty: "Apps appear here after your first dictations.",
  apps_auto: "Automatic ({cat})",
  apps_by_site: "Automatic, by website ({cat})",

  // Keys of the trigger setting
  key_lctrl: "Left Ctrl",
  key_rctrl: "Right Ctrl",
  key_ralt: "Right Alt (AltGr)",

  // Home
  ready_title: "Ready to dictate",
  ready_text: "Hold {key}, speak, then release. The text is typed where your cursor is.",
  ready_handsfree: "Hands-free: double-tap {key}, speak as long as you want, then tap {key} once to finish. Escape cancels.",
  nokey_title: "Add an API key to start",
  nokey_text: "Speaking To Me needs a Mistral or Gemini key to turn your voice into text.",
  open_settings: "Open settings",
  try_title: "Try it here",
  try_ph: "Click here, hold {key}, speak, release…",
  recent_title: "This session",
  recent_empty: "Your dictations appear here. Nothing is kept after you quit, and no audio is ever stored.",
  copy: "Copy",
  copied: "Copied",
  words: "{n} words",
  seconds: "{n} s",

  // Onboarding
  ob_welcome: "Welcome to Speaking To Me",
  ob_intro: "Three steps and you can dictate in any app.",
  ob_step: "Step {n} of 3",
  ob_keys_title: "Connect a voice service",
  ob_keys_text:
    "Your voice is sent to the service to be transcribed, then the audio is discarded. Mistral is recommended: it was the fastest and most accurate in our tests. Gemini can be added as a backup.",
  ob_mic_title: "Choose your microphone",
  ob_mic_text: "Speak to check that the level moves.",
  ob_try_title: "Try it",
  ob_try_text: "Click in the box, hold {key}, say a sentence, then release.",
  next: "Next",
  back: "Back",
  finish: "Start using Speaking To Me",
  skip_try: "Skip",

  // Keys
  provider_mistral: "Mistral",
  provider_mistral_hint: "Recommended. Voxtral transcription + Mistral Medium rewrite. Hosted in Europe.",
  provider_gemini: "Google Gemini",
  provider_gemini_hint: "Backup, used if Mistral does not answer. Key from Google AI Studio.",
  key_ph: "Paste your API key",
  key_get: "Get a key",
  key_saved: "Key saved",
  key_set: "Key saved, encrypted on this PC",
  key_save: "Check and save",
  key_checking: "Checking…",
  key_replace: "Replace",
  key_remove: "Remove",

  // Microphone
  mic_label: "Microphone",
  mic_auto: "Windows default ({name})",
  mic_auto_none: "Windows default",
  mic_test: "Test",
  mic_stop: "Stop",
  mic_hint: "\"Windows default\" follows the device you choose in Windows, for example when you plug in a headset.",

  // Settings
  s_general: "General",
  s_dictation: "Dictation",
  s_microphone: "Microphone",
  s_providers: "Voice services",
  s_about: "About",
  ui_language: "Interface language",
  lang_auto: "Same as Windows",
  appearance: "Appearance",
  app_auto: "Same as Windows",
  app_light: "Light",
  app_dark: "Dark",
  autostart: "Start with Windows",
  trigger: "Key to hold while speaking",
  trigger_hint: "Shortcuts such as Ctrl+C still work: a dictation starts only when the key is held alone.",
  dict_lang: "Language you speak",
  dict_lang_auto: "Detect automatically (mixing languages is fine)",
  style: "Style",
  style_formal: "Formal: capitals and full punctuation",
  style_casual: "Casual: capitals, light punctuation",
  "style_very-casual": "Very casual: lowercase, light punctuation",
  level: "Correction",
  level_raw: "None: exactly what was heard",
  level_clean: "Clean: removes \"um\", repetitions and self-corrections",
  level_rewrite: "Rewrite: also smooths the sentences",
  models: "Models: {stt} then {chat}. Backup: {fallback}.",
  version: "Version {v}",
  privacy: "No audio is stored: each recording is sent to the voice service, then discarded.",
  saved: "Saved",

  // Pill and errors
  listening: "Listening",
  handsfree: "Hands-free",
  esc_hint: "Esc cancels",
  mic_fallback: "default mic",
  processing: "Writing…",
  bubble_tip: "Click to dictate, click again to finish. Drag to move.",
  s_activation: "Activation",
  hands_free_opt: "Double-tap the key for hands-free dictation",
  hands_free_hint: "Tap the key once more to finish, or press Escape to cancel.",
  floating_opt: "Show a floating microphone button",
  floating_hint: "Always on top, can be dragged anywhere. Click to start, click again to finish.",
  "E:no_key": "No API key: open the settings",
  "E:silence": "Nothing heard",
  "E:no_mic": "No microphone found",
  "E:mic": "Microphone unavailable",
  "E:bad_key": "This key is refused by the service",
  "E:network": "No connection to the service",
  "E:clipboard": "Could not paste the text",
  "E:busy": "Busy, try again",
  "E:quota": "Quota reached at the voice service",
  "E:timeout": "The voice service is too slow, try again",
  "E:service": "The voice service is down, try again",
  "E:provider": "The voice service refused the request",
  "E:audio": "Could not read the recording",
  "E:elevated": "Admin app: text copied, paste it with Ctrl+V",
  "E:autostart": "Could not change the Windows startup setting",
  "E:empty": "Paste a key first",
  "E:dpapi": "Could not encrypt the key",
  error_generic: "Error: {msg}",
  "E:db": "Could not save to the local database",
};

type Dict = typeof en;

const fr: Dict = {
  app_name: "Speaking To Me",
  nav_home: "Accueil",
  nav_settings: "Réglages",
  nav_dictionary: "Dictionnaire",
  nav_styles: "Styles",
  soon: "Bientôt : historique et statistiques",

  dict_title: "Dictionnaire",
  dict_intro:
    "Les mots que le service vocal doit reconnaître et écrire à votre façon (noms, marques, jargon), et les remplacements automatiques.",
  dict_term: "Mot ou nom",
  dict_replace: "Remplacement",
  dict_term_ph: "ex. WinPaste, Tristan Hervouet",
  dict_from_ph: "Quand je dis… (ex. btw)",
  dict_to_ph: "écrire… (ex. by the way)",
  dict_add: "Ajouter",
  dict_search: "Rechercher",
  dict_empty: "Aucun mot pour l'instant. Ajoutez les noms et termes souvent mal écrits.",
  dict_count: "{n} entrées",
  dict_bulk: "En ajouter plusieurs d'un coup",
  dict_bulk_ph: "Un par ligne. Utilisez  a -> b  pour un remplacement.",
  dict_bulk_add: "Ajouter ces lignes",
  dict_bulk_done: "{n} entrées ajoutées",
  dict_edit: "Modifier",
  dict_save: "Enregistrer",
  dict_cancel: "Annuler",
  dict_delete: "Supprimer",
  dict_replaced_by: "→",

  styles_title: "Styles par application",
  styles_intro:
    "Speaking To Me reconnaît l'application dans laquelle vous dictez et adapte le texte : des paragraphes pour un email, un bloc court pour un message, des termes exacts pour un prompt d'IA.",
  short_formal: "Formel",
  short_casual: "Décontracté",
  "short_very-casual": "Très décontracté",
  short_raw: "Aucune",
  short_clean: "Nettoyée",
  short_rewrite: "Réécrite",
  cat_email: "Email",
  cat_email_ex: "Outlook, Gmail, Thunderbird…",
  cat_messaging: "Messages",
  cat_messaging_ex: "Teams, Slack, WhatsApp, Discord…",
  cat_ai: "Prompts d'IA et code",
  cat_ai_ex: "ChatGPT, Claude, Gemini, VS Code, terminal…",
  cat_document: "Documents",
  cat_document_ex: "Word, Google Docs, Notion, Bloc-notes…",
  cat_other: "Tout le reste",
  cat_other_ex: "Toutes les autres applications et sites",
  apps_title: "Vos applications",
  apps_intro: "Les applications où vous avez dicté. Changez la catégorie si le choix automatique ne convient pas.",
  apps_empty: "Les applications apparaissent ici après vos premières dictées.",
  apps_auto: "Automatique ({cat})",
  apps_by_site: "Automatique, selon le site ({cat})",

  key_lctrl: "Ctrl gauche",
  key_rctrl: "Ctrl droit",
  key_ralt: "Alt droit (AltGr)",

  ready_title: "Prêt à dicter",
  ready_text: "Maintenez {key}, parlez, puis relâchez. Le texte s'écrit là où se trouve votre curseur.",
  ready_handsfree: "Mains libres : appuyez deux fois sur {key}, parlez aussi longtemps que vous voulez, puis appuyez une fois sur {key} pour terminer. Échap annule.",
  nokey_title: "Ajoutez une clé API pour commencer",
  nokey_text: "Speaking To Me a besoin d'une clé Mistral ou Gemini pour transformer votre voix en texte.",
  open_settings: "Ouvrir les réglages",
  try_title: "Essayez ici",
  try_ph: "Cliquez ici, maintenez {key}, parlez, relâchez…",
  recent_title: "Cette session",
  recent_empty: "Vos dictées s'affichent ici. Rien n'est gardé quand vous quittez, et aucun audio n'est jamais conservé.",
  copy: "Copier",
  copied: "Copié",
  words: "{n} mots",
  seconds: "{n} s",

  ob_welcome: "Bienvenue dans Speaking To Me",
  ob_intro: "Trois étapes et vous pourrez dicter dans n'importe quelle application.",
  ob_step: "Étape {n} sur 3",
  ob_keys_title: "Connectez un service vocal",
  ob_keys_text:
    "Votre voix est envoyée au service pour être transcrite, puis l'audio est supprimé. Mistral est recommandé : c'est le plus rapide et le plus précis de nos tests. Gemini peut servir de secours.",
  ob_mic_title: "Choisissez votre micro",
  ob_mic_text: "Parlez pour vérifier que le niveau bouge.",
  ob_try_title: "Essayez",
  ob_try_text: "Cliquez dans la zone, maintenez {key}, dites une phrase, puis relâchez.",
  next: "Suivant",
  back: "Retour",
  finish: "Commencer à utiliser Speaking To Me",
  skip_try: "Passer",

  provider_mistral: "Mistral",
  provider_mistral_hint: "Recommandé. Transcription Voxtral + réécriture Mistral Medium. Hébergé en Europe.",
  provider_gemini: "Google Gemini",
  provider_gemini_hint: "Secours, utilisé si Mistral ne répond pas. Clé à créer sur Google AI Studio.",
  key_ph: "Collez votre clé API",
  key_get: "Obtenir une clé",
  key_saved: "Clé enregistrée",
  key_set: "Clé enregistrée, chiffrée sur ce PC",
  key_save: "Vérifier et enregistrer",
  key_checking: "Vérification…",
  key_replace: "Remplacer",
  key_remove: "Supprimer",

  mic_label: "Micro",
  mic_auto: "Micro par défaut de Windows ({name})",
  mic_auto_none: "Micro par défaut de Windows",
  mic_test: "Tester",
  mic_stop: "Arrêter",
  mic_hint: "« Par défaut » suit le périphérique choisi dans Windows, par exemple quand vous branchez un casque.",

  s_general: "Général",
  s_dictation: "Dictée",
  s_microphone: "Micro",
  s_providers: "Services vocaux",
  s_about: "À propos",
  ui_language: "Langue de l'interface",
  lang_auto: "Comme Windows",
  appearance: "Apparence",
  app_auto: "Comme Windows",
  app_light: "Clair",
  app_dark: "Sombre",
  autostart: "Lancer au démarrage de Windows",
  trigger: "Touche à maintenir pour parler",
  trigger_hint: "Les raccourcis comme Ctrl+C fonctionnent toujours : la dictée ne démarre que si la touche est maintenue seule.",
  dict_lang: "Langue parlée",
  dict_lang_auto: "Détection automatique (mélanger les langues est possible)",
  style: "Style",
  style_formal: "Formel : majuscules et ponctuation complète",
  style_casual: "Décontracté : majuscules, ponctuation légère",
  "style_very-casual": "Très décontracté : minuscules, ponctuation légère",
  level: "Correction",
  level_raw: "Aucune : exactement ce qui a été entendu",
  level_clean: "Nettoyée : retire les « euh », répétitions et autocorrections",
  level_rewrite: "Réécrite : rend aussi les phrases plus fluides",
  models: "Modèles : {stt} puis {chat}. Secours : {fallback}.",
  version: "Version {v}",
  privacy: "Aucun audio n'est conservé : chaque enregistrement est envoyé au service vocal, puis supprimé.",
  saved: "Enregistré",

  listening: "J'écoute",
  handsfree: "Mains libres",
  esc_hint: "Échap annule",
  mic_fallback: "micro par défaut",
  processing: "Écriture…",
  bubble_tip: "Cliquez pour dicter, cliquez à nouveau pour terminer. Faites glisser pour déplacer.",
  s_activation: "Déclenchement",
  hands_free_opt: "Appuyer deux fois sur la touche pour dicter en mains libres",
  hands_free_hint: "Appuyez une fois de plus sur la touche pour terminer, ou sur Échap pour annuler.",
  floating_opt: "Afficher un bouton micro flottant",
  floating_hint: "Toujours visible, déplaçable où vous voulez. Un clic pour commencer, un autre pour terminer.",
  "E:no_key": "Pas de clé API : ouvrez les réglages",
  "E:silence": "Rien entendu",
  "E:no_mic": "Aucun micro trouvé",
  "E:mic": "Micro indisponible",
  "E:bad_key": "Cette clé est refusée par le service",
  "E:network": "Pas de connexion au service",
  "E:clipboard": "Impossible de coller le texte",
  "E:busy": "Occupé, réessayez",
  "E:quota": "Quota atteint chez le service vocal",
  "E:timeout": "Le service vocal est trop lent, réessayez",
  "E:service": "Le service vocal est en panne, réessayez",
  "E:provider": "Le service vocal a refusé la demande",
  "E:audio": "Impossible de lire l'enregistrement",
  "E:elevated": "App administrateur : texte copié, collez-le avec Ctrl+V",
  "E:autostart": "Impossible de modifier le lancement au démarrage",
  "E:empty": "Collez d'abord une clé",
  "E:dpapi": "Impossible de chiffrer la clé",
  error_generic: "Erreur : {msg}",
  "E:db": "Impossible d'enregistrer dans la base locale",
};

const LANGUAGES: Record<string, Dict> = { en, fr };
export type Key = keyof Dict;

let current: Dict = en;

export function resolveLanguage(setting: string): string {
  if (setting === "fr" || setting === "en") return setting;
  return navigator.language.toLowerCase().startsWith("fr") ? "fr" : "en";
}

export function setLanguage(setting: string) {
  const lang = resolveLanguage(setting);
  current = LANGUAGES[lang] ?? en;
  document.documentElement.lang = lang;
}

export function t(key: Key, vars: Record<string, string | number> = {}): string {
  let s: string = current[key] ?? en[key] ?? key;
  for (const [k, v] of Object.entries(vars)) s = s.replaceAll(`{${k}}`, String(v));
  return s;
}

/** Turns an error code from Rust ("E:mic:details") into a sentence. */
export function errorText(e: unknown): string {
  const msg = String(e ?? "");
  const parts = msg.split(":");
  const code = parts.slice(0, 2).join(":");
  if (code in en) {
    const detail = parts.slice(2).join(":").trim();
    return detail && /^\d+$/.test(detail) ? `${t(code as Key)} (HTTP ${detail})` : t(code as Key);
  }
  return t("error_generic", { msg: msg.length > 160 ? msg.slice(0, 160) + "…" : msg });
}

/** Native names of the dictation languages offered in the settings. */
export const SPOKEN: Record<string, string> = {
  fr: "Français",
  en: "English",
  es: "Español",
  de: "Deutsch",
  it: "Italiano",
  pt: "Português",
  nl: "Nederlands",
  pl: "Polski",
  ja: "日本語",
  zh: "中文",
  ar: "العربية",
};
