import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { cs, type I18nKey } from "./cs";
import { en } from "./en";
import type { AppConfig, EffectStyle, MoodKind } from "../types/lumaflow";

export type Locale = "cs" | "en";

const dictionaries = { cs, en };

export function detectSystemLocale(): Locale {
  if (typeof navigator === "undefined") return "en";
  const lang = (navigator.language || "").toLowerCase();
  return lang.startsWith("cs") || lang.startsWith("sk") ? "cs" : "en";
}

const locale = ref<Locale>(detectSystemLocale());

function applyHtmlLang(lang: Locale) {
  if (typeof document !== "undefined") {
    document.documentElement.lang = lang;
  }
}

export function useI18n() {
  function t(key: I18nKey, params?: Record<string, string | number>): string {
    let text: string = dictionaries[locale.value][key] ?? dictionaries.en[key] ?? key;
    if (params) {
      for (const [k, v] of Object.entries(params)) {
        text = text.replace(`{${k}}`, String(v));
      }
    }
    return text;
  }

  function tMood(mood: MoodKind | null): string {
    if (mood === null) return t("mood.auto");
    const key = `mood.${mood}` as I18nKey;
    return t(key);
  }

  function tMoodDesc(mood: MoodKind | null): string {
    if (mood === null) return t("mood.autoDesc");
    const key = `mood.${mood}Desc` as I18nKey;
    return t(key);
  }

  function tEffect(style: EffectStyle): string {
    const key = `effect.${style}` as I18nKey;
    return t(key);
  }

  function tEffectDesc(style: EffectStyle): string {
    const key = `effect.${style}Desc` as I18nKey;
    return t(key);
  }

  async function initLocale(savedLanguage: string | null | undefined) {
    if (savedLanguage === "cs" || savedLanguage === "en") {
      locale.value = savedLanguage;
      applyHtmlLang(savedLanguage);
      return;
    }
    // First launch without saved preference -> auto-detect OS/WebView locale & persist
    const detected = detectSystemLocale();
    locale.value = detected;
    applyHtmlLang(detected);
    try {
      await invoke<AppConfig>("set_language", { language: detected });
    } catch (err) {
      console.warn("Could not persist detected locale:", err);
    }
  }

  async function setLocale(next: Locale) {
    locale.value = next;
    applyHtmlLang(next);
    try {
      await invoke<AppConfig>("set_language", { language: next });
    } catch (err) {
      console.warn("Could not save locale:", err);
    }
  }

  return {
    locale,
    t,
    tMood,
    tMoodDesc,
    tEffect,
    tEffectDesc,
    initLocale,
    setLocale,
  };
}
