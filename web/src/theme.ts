import { useSyncExternalStore } from "react";

/** Appearance is a per-device preference: it never leaves the browser and
 * storage failures (private windows, blocked site data) fall back to System. */
export type Theme = "system" | "light" | "dark";
const key = "lkjmc.theme";
const listeners = new Set<() => void>();
let current: Theme = read();

function read(): Theme {
  try {
    const value = localStorage.getItem(key);
    return value === "light" || value === "dark" ? value : "system";
  } catch {
    return "system";
  }
}
function apply(theme: Theme) {
  const root = document.documentElement;
  if (theme === "system") delete root.dataset.theme;
  else root.dataset.theme = theme;
}
export function initTheme() {
  apply(current);
}
export function setTheme(theme: Theme) {
  current = theme;
  try {
    if (theme === "system") localStorage.removeItem(key);
    else localStorage.setItem(key, theme);
  } catch {
    // The choice still applies to this page view.
  }
  apply(theme);
  listeners.forEach((listener) => listener());
}
export function useTheme() {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => current,
  );
}
