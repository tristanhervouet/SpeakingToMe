import { invoke } from "@tauri-apps/api/core";

export interface Settings {
  language: string;
  appearance: string;
  microphone: string;
  trigger: string;
  dictation_language: string;
  style: string;
  level: string;
  autostart: boolean;
  onboarded: boolean;
  hands_free: boolean;
  floating_button: boolean;
  button_position: [number, number] | null;
}

export interface KeyStatus {
  mistral: boolean;
  gemini: boolean;
}

export interface Microphones {
  devices: string[];
  default: string | null;
}

export interface AppInfo {
  version: string;
  stt_model: string;
  chat_model: string;
  fallback_model: string;
}

export interface DictationState {
  state: "idle" | "listening" | "handsfree" | "processing" | "error";
  message: string;
}

export interface DictationResult {
  text: string;
  raw: string;
  language: string | null;
  audio_ms: number;
  total_ms: number;
  pipeline: string;
}

export type Provider = "mistral" | "gemini";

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
  removeApiKey: (provider: Provider) => invoke<void>("remove_api_key", { provider }),
  listMicrophones: () => invoke<Microphones>("list_microphones"),
  micTestStart: (microphone: string) => invoke<string>("mic_test_start", { microphone }),
  micTestStop: () => invoke<void>("mic_test_stop"),
  appInfo: () => invoke<AppInfo>("app_info"),
  toggleDictation: () => invoke<void>("toggle_dictation"),
};

export const KEY_URLS: Record<Provider, string> = {
  mistral: "https://console.mistral.ai/api-keys",
  gemini: "https://aistudio.google.com/app/apikey",
};

export function applyTheme(appearance: string) {
  const root = document.documentElement;
  if (appearance === "light" || appearance === "dark") root.dataset.theme = appearance;
  else delete root.dataset.theme;
}
