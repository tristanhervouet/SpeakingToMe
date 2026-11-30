import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { check, type Update } from "@tauri-apps/plugin-updater";

/** Last update found, shared by the automatic check and the settings. */
let found: Update | null = null;
const listeners = new Set<(u: Update | null) => void>();

/** Looks for a newer version. Returns null when the app is up to date. */
export async function checkForUpdate(): Promise<Update | null> {
  found = await check();
  listeners.forEach((l) => l(found));
  return found;
}

/** Downloads and installs the update found, then restarts the app. */
export async function installUpdate(): Promise<void> {
  if (!found) return;
  await found.downloadAndInstall();
  await invoke("restart_app");
}

/** The update found so far, kept in sync with later checks. */
export function usePendingUpdate(): Update | null {
  const [u, setU] = useState<Update | null>(found);
  useEffect(() => {
    listeners.add(setU);
    return () => {
      listeners.delete(setU);
    };
  }, []);
  return u;
}

/** Checks 15 s after start, then every 6 hours. Offline errors are ignored. */
export function useAutoUpdateCheck() {
  useEffect(() => {
    const run = () => checkForUpdate().catch(() => {});
    const first = window.setTimeout(run, 15_000);
    const every = window.setInterval(run, 6 * 3600 * 1000);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(every);
    };
  }, []);
}
