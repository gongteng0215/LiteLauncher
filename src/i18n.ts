import enUS from "../locales/en-US.json";
import zhCN from "../locales/zh-CN.json";

export type Locale = "zh-CN" | "en-US";
export type Messages = typeof zhCN;

const DICTS: Record<Locale, Messages> = {
  "zh-CN": zhCN,
  "en-US": enUS,
};

export function normalizeLocale(raw: string | null | undefined): Locale {
  if (!raw) return "zh-CN";
  return raw.toLowerCase().startsWith("en") ? "en-US" : "zh-CN";
}

export function getMessages(locale: Locale): Messages {
  return DICTS[locale];
}

export function interpolate(template: string, vars: Record<string, string | number>): string {
  return template.replace(/\{\{(\w+)\}\}/g, (_, key: string) => String(vars[key] ?? ""));
}

export function lookupKey(messages: Messages, dottedKey: string): string {
  let cur: unknown = messages;
  for (const part of dottedKey.split(".")) {
    if (cur && typeof cur === "object" && part in cur) {
      cur = (cur as Record<string, unknown>)[part];
    } else {
      return dottedKey;
    }
  }
  return typeof cur === "string" ? cur : dottedKey;
}
