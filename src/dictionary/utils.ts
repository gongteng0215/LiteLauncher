import { invoke } from "@tauri-apps/api/core";

export interface DictionaryEntry {
  word: string;
  phonetic: string;
  definition: string;
  translation: string;
  pos: string;
  collins: number;
  oxford: number;
  tag: string;
  exchange: string;
  lemmaFrom?: string | null;
}

export interface DictionaryLookupResult {
  query: string;
  mode: "en" | "zh";
  entry: DictionaryEntry | null;
  candidates: DictionaryEntry[];
  packType: "full" | "core" | "missing" | string;
  wordCount: number;
}

export interface DictionaryStatus {
  packType: "full" | "core" | "missing" | string;
  wordCount: number;
  hasFts: boolean;
  dbPath: string;
  downloading: boolean;
  downloadProgress: number;
}

export interface DictBookmarkRecord {
  word: string;
  phonetic: string;
  translation: string;
  note: string;
  favorite: boolean;
  updatedAt: number;
}

export interface DictionaryDownloadProgress {
  phase: string;
  percent: number;
  downloadedMb: number;
  totalMb: number;
  message: string;
}

export interface SelectionPopupPayload {
  mode: "dictionary" | "translate" | "empty" | "error" | string;
  sourceText: string;
  entry: DictionaryEntry | null;
  candidates: DictionaryEntry[];
  translatedText: string | null;
  provider: string | null;
  message: string | null;
  isFavorite: boolean;
  packType: string;
  wordCount: number;
}

export interface PosLine {
  pos: string | null;
  text: string;
}

export interface PosDistribution {
  pos: string;
  percent: number;
}

export interface ExamBadge {
  code: string;
  label: string;
  tone: "emerald" | "sky" | "violet" | "amber" | "rose" | "indigo";
}

export interface ExchangeItem {
  code: string;
  label: string;
  value: string;
}

const POS_PREFIX_RE = /^(n|v|vt|vi|adj|adv|prep|conj|pron|int|art|num|aux|pl|abbr|a|ad)\.\s*(.*)$/i;

export function parsePosLines(raw: string): PosLine[] {
  if (!raw) return [];
  const normalized = raw.replace(/\\n/g, "\n").replace(/\r\n/g, "\n");
  return normalized
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => {
      const m = line.match(POS_PREFIX_RE);
      if (m) {
        return { pos: `${m[1].toLowerCase()}.`, text: m[2].trim() };
      }
      return { pos: null, text: line };
    });
}

export function posBadgeClass(pos: string | null): string {
  switch (pos) {
    case "n.":
    case "pl.":
      return "bg-sky-500/15 text-sky-600 dark:text-sky-300 border-sky-500/30";
    case "v.":
    case "vt.":
    case "vi.":
    case "aux.":
      return "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300 border-emerald-500/30";
    case "adj.":
    case "a.":
      return "bg-amber-500/15 text-amber-600 dark:text-amber-300 border-amber-500/30";
    case "adv.":
    case "ad.":
      return "bg-violet-500/15 text-violet-600 dark:text-violet-300 border-violet-500/30";
    case "prep.":
    case "conj.":
    case "pron.":
      return "bg-rose-500/15 text-rose-600 dark:text-rose-300 border-rose-500/30";
    default:
      return "bg-slate-500/15 text-slate-600 dark:text-slate-300 border-slate-500/30";
  }
}

export function parsePosDistribution(posStr: string): PosDistribution[] {
  if (!posStr) return [];
  const out: PosDistribution[] = [];
  for (const seg of posStr.split("/")) {
    const [k, v] = seg.split(":");
    const pct = Number(v);
    if (k && Number.isFinite(pct) && pct > 0) {
      out.push({ pos: k.trim().toLowerCase(), percent: pct });
    }
  }
  return out.sort((a, b) => b.percent - a.percent);
}

const EXAM_MAP: Record<string, { zh: string; en: string; tone: ExamBadge["tone"] }> = {
  zk: { zh: "中考", en: "ZK", tone: "emerald" },
  gk: { zh: "高考", en: "GK", tone: "emerald" },
  cet4: { zh: "四级", en: "CET4", tone: "sky" },
  cet6: { zh: "六级", en: "CET6", tone: "sky" },
  ky: { zh: "考研", en: "KY", tone: "violet" },
  toefl: { zh: "托福", en: "TOEFL", tone: "indigo" },
  ielts: { zh: "雅思", en: "IELTS", tone: "indigo" },
  gre: { zh: "GRE", en: "GRE", tone: "rose" },
};

export function parseExamTags(tagStr: string, isZh: boolean): ExamBadge[] {
  if (!tagStr) return [];
  const seen = new Set<string>();
  const out: ExamBadge[] = [];
  for (const raw of tagStr.split(/\s+/)) {
    const code = raw.trim().toLowerCase();
    if (!code || seen.has(code)) continue;
    const spec = EXAM_MAP[code];
    if (spec) {
      seen.add(code);
      out.push({ code, label: isZh ? spec.zh : spec.en, tone: spec.tone });
    }
  }
  return out;
}

export function examBadgeToneClass(tone: ExamBadge["tone"]): string {
  switch (tone) {
    case "emerald":
      return "bg-emerald-500/12 text-emerald-600 dark:text-emerald-300 border-emerald-500/25";
    case "sky":
      return "bg-sky-500/12 text-sky-600 dark:text-sky-300 border-sky-500/25";
    case "violet":
      return "bg-violet-500/12 text-violet-600 dark:text-violet-300 border-violet-500/25";
    case "amber":
      return "bg-amber-500/12 text-amber-600 dark:text-amber-300 border-amber-500/25";
    case "indigo":
      return "bg-indigo-500/12 text-indigo-600 dark:text-indigo-300 border-indigo-500/25";
    case "rose":
      return "bg-rose-500/12 text-rose-600 dark:text-rose-300 border-rose-500/25";
  }
}

const EXCHANGE_LABELS: Record<string, { zh: string; en: string }> = {
  p: { zh: "过去式", en: "Past" },
  d: { zh: "过去分词", en: "Past part." },
  i: { zh: "现在分词", en: "Present part." },
  "3": { zh: "第三人称单数", en: "3rd sing." },
  s: { zh: "复数", en: "Plural" },
  r: { zh: "比较级", en: "Comp." },
  t: { zh: "最高级", en: "Superl." },
  "0": { zh: "原形", en: "Lemma" },
};

export function parseExchange(exchangeStr: string, isZh: boolean): ExchangeItem[] {
  if (!exchangeStr) return [];
  const out: ExchangeItem[] = [];
  for (const part of exchangeStr.split("/")) {
    const idx = part.indexOf(":");
    if (idx <= 0) continue;
    const code = part.slice(0, idx).trim();
    const val = part.slice(idx + 1).trim();
    if (!val || code === "1") continue;
    const spec = EXCHANGE_LABELS[code];
    if (!spec) continue;
    out.push({ code, label: isZh ? spec.zh : spec.en, value: val });
  }
  return out;
}

export function compactTranslationPreview(raw: string): string {
  return raw.replace(/\\n/g, " · ").replace(/\n/g, " · ").replace(/\s+/g, " ").trim();
}

// ==================== Dual-mode US/UK Pronunciation Engine ====================

const audioDataUrlCache = new Map<string, string>();
let activeAudioEl: HTMLAudioElement | null = null;

function speakWithWebSpeech(word: string, accent: "us" | "uk"): Promise<void> {
  return new Promise((resolve) => {
    if (typeof window === "undefined" || !("speechSynthesis" in window)) {
      resolve();
      return;
    }
    try {
      window.speechSynthesis.cancel();
      const utter = new SpeechSynthesisUtterance(word);
      const targetLang = accent === "uk" ? "en-GB" : "en-US";
      utter.lang = targetLang;
      utter.rate = 0.96;
      const voices = window.speechSynthesis.getVoices();
      const matched =
        voices.find((v) => v.lang.toLowerCase() === targetLang.toLowerCase()) ||
        voices.find((v) => v.lang.toLowerCase().startsWith("en"));
      if (matched) utter.voice = matched;
      utter.onend = () => resolve();
      utter.onerror = () => resolve();
      window.speechSynthesis.speak(utter);
    } catch {
      resolve();
    }
  });
}

function playDataUrlAudio(dataUrl: string): Promise<void> {
  return new Promise((resolve, reject) => {
    if (activeAudioEl) {
      activeAudioEl.pause();
      activeAudioEl.currentTime = 0;
      activeAudioEl = null;
    }
    const audio = new Audio(dataUrl);
    activeAudioEl = audio;
    audio.onended = () => {
      if (activeAudioEl === audio) activeAudioEl = null;
      resolve();
    };
    audio.onerror = () => {
      if (activeAudioEl === audio) activeAudioEl = null;
      reject(new Error("audio decode failed"));
    };
    audio.play().catch(reject);
  });
}

/**
 * Plays real human US/UK pronunciation (via Rust-cached Youdao MP3),
 * automatically falling back to offline WebView2 SpeechSynthesis if offline.
 */
export async function speakWord(
  word: string,
  accent: "us" | "uk" = "us"
): Promise<"human" | "tts"> {
  const clean = word.trim();
  if (!clean) return "tts";
  const cacheKey = `${accent}:${clean.toLowerCase()}`;
  try {
    let dataUrl = audioDataUrlCache.get(cacheKey);
    if (!dataUrl) {
      dataUrl = await invoke<string>("dictionary_get_audio", { word: clean, accent });
      if (audioDataUrlCache.size > 120) {
        const firstKey = audioDataUrlCache.keys().next().value;
        if (firstKey) audioDataUrlCache.delete(firstKey);
      }
      audioDataUrlCache.set(cacheKey, dataUrl);
    }
    await playDataUrlAudio(dataUrl);
    return "human";
  } catch {
    await speakWithWebSpeech(clean, accent);
    return "tts";
  }
}
