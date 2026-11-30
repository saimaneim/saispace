/**
 * English is the source language: every visible text is written in English
 * and `t()` looks up its Spanish version when that language is selected.
 * The language is fixed for a page load (changing it reloads the window), so
 * module-level constants can call `t()` safely.
 */
import { ES } from "./es";

export type Lang = "en" | "es";

const STORAGE_KEY = "saispace.lang";

function readStoredLang(): Lang {
  try {
    return localStorage.getItem(STORAGE_KEY) === "es" ? "es" : "en";
  } catch {
    return "en";
  }
}

let current: Lang = readStoredLang();

export function getLang(): Lang {
  return current;
}

/** Locale for `Intl` formatters. */
export function getLocale(): string {
  return current === "es" ? "es-ES" : "en-GB";
}

/** Switches the language for the code that runs from now on. */
export function applyLang(next: Lang): void {
  current = next;
  try {
    localStorage.setItem(STORAGE_KEY, next);
  } catch {
    // Not persisted: the choice lasts until the page reloads.
  }
  try {
    document.documentElement.lang = next;
  } catch {
    // No document (tests).
  }
}

/** Saves the language and reloads the window so every screen picks it up. */
export function setLang(next: Lang): void {
  applyLang(next);
  try {
    window.location.reload();
  } catch {
    // No reload in tests.
  }
}

/** `t("Add {name}", { name })`: the text in the current language. */
export function t(text: string, vars?: Record<string, string | number>): string {
  const base = current === "es" ? (ES[text] ?? text) : text;
  if (!vars) return base;
  return base.replace(/\{(\w+)\}/g, (match, key: string) =>
    key in vars ? String(vars[key]) : match,
  );
}

/** `plural(n, "{n} lookup", "{n} lookups")`. */
export function plural(count: number, one: string, other: string): string {
  return t(count === 1 ? one : other, { n: count });
}

try {
  document.documentElement.lang = current;
} catch {
  // No document (tests).
}
