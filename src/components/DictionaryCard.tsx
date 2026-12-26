import { useEffect, useState } from "react";
import {
  type DictionaryEntry,
  examBadgeToneClass,
  parseExamTags,
  parseExchange,
  parsePosDistribution,
  parsePosLines,
  posBadgeClass,
  speakWord,
} from "../dictionary/utils";

interface DictionaryCardProps {
  entry: DictionaryEntry;
  isZh: boolean;
  compact?: boolean;
  darkSurface?: boolean;
  isFavorite?: boolean;
  note?: string;
  onToggleFavorite?: () => void;
  onSaveNote?: (note: string) => void;
  onSelectWord?: (word: string) => void;
  onCopy?: (text: string) => void;
  onOpenFull?: () => void;
}

export function DictionaryCard({
  entry,
  isZh,
  compact = false,
  darkSurface = false,
  isFavorite = false,
  note = "",
  onToggleFavorite,
  onSaveNote,
  onSelectWord,
  onCopy,
  onOpenFull,
}: DictionaryCardProps) {
  const [speaking, setSpeaking] = useState<"us" | "uk" | null>(null);
  const [showEnDef, setShowEnDef] = useState(!compact);
  const [noteDraft, setNoteDraft] = useState(note);
  const [noteSaved, setNoteSaved] = useState(false);

  useEffect(() => {
    setNoteDraft(note);
  }, [note, entry.word]);

  useEffect(() => {
    setShowEnDef(!compact);
  }, [compact, entry.word]);

  const posLines = parsePosLines(entry.translation);
  const enDefLines = parsePosLines(entry.definition);
  const examTags = parseExamTags(entry.tag, isZh);
  const exchanges = parseExchange(entry.exchange, isZh);
  const posDist = parsePosDistribution(entry.pos);

  const handleSpeak = async (accent: "us" | "uk") => {
    setSpeaking(accent);
    try {
      await speakWord(entry.word, accent);
    } finally {
      setSpeaking((cur) => (cur === accent ? null : cur));
    }
  };

  const handleCopyMeaning = () => {
    const cleanTrans = entry.translation.replace(/\\n/g, "\n");
    const text = entry.phonetic
      ? `${entry.word} /${entry.phonetic}/\n${cleanTrans}`
      : `${entry.word}\n${cleanTrans}`;
    if (onCopy) {
      onCopy(text);
    } else if (navigator.clipboard) {
      navigator.clipboard.writeText(text).catch(() => {});
    }
  };

  const fgPrimary = darkSurface ? "text-white" : "text-[var(--fg)]";
  const fgMuted = darkSurface ? "text-white/65" : "text-[var(--fg-muted)]";
  const borderCls = darkSurface ? "border-white/12" : "border-[var(--border)]";
  const subtleBg = darkSurface ? "bg-white/6" : "bg-[var(--surface-subtle)]";

  return (
    <div className={`space-y-3 ${compact ? "text-xs" : "text-sm"} ${fgPrimary}`}>
      {/* Headword + actions */}
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-baseline gap-2">
            <h2
              className={`font-bold tracking-tight select-text break-words ${
                compact ? "text-xl leading-snug" : "text-[26px] leading-tight"
              }`}
              style={{ fontFamily: "Georgia, 'Segoe UI', serif" }}
            >
              {entry.word}
            </h2>
            {entry.lemmaFrom && (
              <span
                className={`inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 text-[11px] ${borderCls} ${subtleBg} ${fgMuted}`}
              >
                {isZh ? "原形 ←" : "Lemma ←"}{" "}
                <span className="font-mono">{entry.lemmaFrom}</span>
              </span>
            )}
          </div>

          {/* US / UK pronunciation buttons */}
          <div className="mt-2 flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              onClick={() => handleSpeak("us")}
              title={isZh ? "美式真人发音（离线自动降级朗读）" : "US pronunciation"}
              className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium transition-all cursor-pointer ${
                speaking === "us"
                  ? "border-[var(--accent)] bg-[var(--accent)] text-white shadow-sm"
                  : `${borderCls} ${subtleBg} ${fgPrimary} hover:border-[var(--accent)]/60`
              }`}
            >
              <SpeakerIcon active={speaking === "us"} />
              <span>{isZh ? "美" : "US"}</span>
              {entry.phonetic && (
                <span
                  className={`font-mono ${
                    speaking === "us" ? "text-white/90" : fgMuted
                  }`}
                >
                  /{entry.phonetic}/
                </span>
              )}
            </button>

            <button
              type="button"
              onClick={() => handleSpeak("uk")}
              title={isZh ? "英式真人发音（离线自动降级朗读）" : "UK pronunciation"}
              className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium transition-all cursor-pointer ${
                speaking === "uk"
                  ? "border-[var(--accent)] bg-[var(--accent)] text-white shadow-sm"
                  : `${borderCls} ${subtleBg} ${fgPrimary} hover:border-[var(--accent)]/60`
              }`}
            >
              <SpeakerIcon active={speaking === "uk"} />
              <span>{isZh ? "英" : "UK"}</span>
              {entry.phonetic && (
                <span
                  className={`font-mono ${
                    speaking === "uk" ? "text-white/90" : fgMuted
                  }`}
                >
                  /{entry.phonetic}/
                </span>
              )}
            </button>
          </div>
        </div>

        {/* Right action buttons */}
        <div className="flex shrink-0 items-center gap-1">
          {onToggleFavorite && (
            <button
              type="button"
              onClick={onToggleFavorite}
              title={
                isFavorite
                  ? isZh
                    ? "移出生词本"
                    : "Remove from wordbook"
                  : isZh
                    ? "加入生词本"
                    : "Add to wordbook"
              }
              className={`flex h-7 w-7 items-center justify-center rounded-md border transition-colors cursor-pointer ${
                isFavorite
                  ? "border-amber-400/50 bg-amber-500/15 text-amber-400"
                  : `${borderCls} ${subtleBg} ${fgMuted} hover:text-amber-400`
              }`}
            >
              <span className="text-sm leading-none">{isFavorite ? "★" : "☆"}</span>
            </button>
          )}
          <button
            type="button"
            onClick={handleCopyMeaning}
            title={isZh ? "复制词条释义" : "Copy definition"}
            className={`flex h-7 items-center gap-1 rounded-md border px-2 text-[11px] transition-colors cursor-pointer ${borderCls} ${subtleBg} ${fgMuted} hover:text-[var(--fg)]`}
          >
            <svg
              className="h-3.5 w-3.5"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <rect x="9" y="9" width="13" height="13" rx="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
            {!compact && <span>{isZh ? "复制" : "Copy"}</span>}
          </button>
          {onOpenFull && (
            <button
              type="button"
              onClick={onOpenFull}
              title={isZh ? "在完整词典中查看" : "Open in full dictionary"}
              className="flex h-7 items-center gap-1 rounded-md bg-[var(--accent)] px-2 text-[11px] font-medium text-white hover:opacity-90 cursor-pointer"
            >
              <span>{isZh ? "详查" : "Open"}</span>
            </button>
          )}
        </div>
      </div>

      {/* Authority & exam badges */}
      {(entry.oxford === 1 || entry.collins > 0 || examTags.length > 0) && (
        <div className="flex flex-wrap items-center gap-1.5">
          {entry.oxford === 1 && (
            <span className="inline-flex items-center rounded-md border border-amber-500/35 bg-amber-500/14 px-1.5 py-0.5 text-[10px] font-semibold text-amber-500 dark:text-amber-300">
              Oxford 3000
            </span>
          )}
          {entry.collins > 0 && (
            <span
              title={`Collins ${entry.collins}/5`}
              className={`inline-flex items-center gap-0.5 rounded-md border px-1.5 py-0.5 text-[10px] ${borderCls} ${subtleBg}`}
            >
              <span className={fgMuted}>Collins</span>
              <span className="tracking-tight text-amber-400">
                {"★".repeat(Math.min(5, entry.collins))}
              </span>
              <span className="tracking-tight opacity-25">
                {"★".repeat(Math.max(0, 5 - entry.collins))}
              </span>
            </span>
          )}
          {examTags.map((tag) => (
            <span
              key={tag.code}
              className={`inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-medium ${examBadgeToneClass(
                tag.tone
              )}`}
            >
              {tag.label}
            </span>
          ))}
        </div>
      )}

      {/* Color-coded POS Chinese definitions */}
      {posLines.length > 0 && (
        <div className="space-y-1.5 select-text">
          {posLines.map((line, i) => (
            <div key={i} className="flex items-start gap-2 leading-relaxed">
              {line.pos && (
                <span
                  className={`mt-0.5 inline-block shrink-0 rounded border px-1.5 py-0.2 font-mono text-[10px] font-semibold ${posBadgeClass(
                    line.pos
                  )}`}
                >
                  {line.pos}
                </span>
              )}
              <span className={`${compact ? "text-[12.5px]" : "text-[13.5px]"} ${fgPrimary}`}>
                {line.text}
              </span>
            </div>
          ))}
        </div>
      )}

      {/* POS corpus distribution bar (full mode) */}
      {!compact && posDist.length > 0 && (
        <div className={`rounded-lg border p-2.5 ${borderCls} ${subtleBg}`}>
          <div className="mb-1.5 flex items-center justify-between text-[11px]">
            <span className={`font-medium ${fgMuted}`}>
              {isZh ? "语料库词性分布" : "POS Distribution"}
            </span>
            <div className="flex flex-wrap gap-2">
              {posDist.slice(0, 4).map((d) => (
                <span key={d.pos} className={`font-mono text-[10px] ${fgMuted}`}>
                  {d.pos}. {d.percent}%
                </span>
              ))}
            </div>
          </div>
          <div className="flex h-1.5 w-full overflow-hidden rounded-full bg-black/15">
            {posDist.map((d, idx) => {
              const colors = [
                "bg-sky-400",
                "bg-emerald-400",
                "bg-amber-400",
                "bg-violet-400",
                "bg-rose-400",
              ];
              return (
                <div
                  key={d.pos}
                  style={{ width: `${d.percent}%` }}
                  className={colors[idx % colors.length]}
                />
              );
            })}
          </div>
        </div>
      )}

      {/* Word forms / inflections */}
      {exchanges.length > 0 && (
        <div className="space-y-1">
          <div className={`text-[10.5px] font-medium ${fgMuted}`}>
            {isZh ? "词形变化" : "Word Forms"}
          </div>
          <div className="flex flex-wrap gap-1.5">
            {exchanges.map((ex, i) => (
              <button
                key={`${ex.code}-${ex.value}-${i}`}
                type="button"
                onClick={() => onSelectWord?.(ex.value)}
                className={`inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[11px] transition-colors ${
                  onSelectWord ? "cursor-pointer hover:border-[var(--accent)]/55" : "cursor-default"
                } ${borderCls} ${subtleBg}`}
              >
                <span className={fgMuted}>{ex.label}</span>
                <span className="font-medium">{ex.value}</span>
              </button>
            ))}
          </div>
        </div>
      )}

      {/* Collapsible English-English definition */}
      {enDefLines.length > 0 && (
        <div className={`rounded-lg border ${borderCls} ${subtleBg}`}>
          <button
            type="button"
            onClick={() => setShowEnDef((v) => !v)}
            className={`flex w-full items-center justify-between px-2.5 py-1.5 text-left text-[11px] font-medium cursor-pointer ${fgMuted}`}
          >
            <span>
              {isZh
                ? `英英释义 (${enDefLines.length})`
                : `English Definitions (${enDefLines.length})`}
            </span>
            <span>{showEnDef ? "▾" : "▸"}</span>
          </button>
          {showEnDef && (
            <div className={`space-y-1.5 border-t px-2.5 py-2 select-text ${borderCls}`}>
              {enDefLines.slice(0, compact ? 3 : 10).map((line, i) => (
                <div key={i} className="flex items-start gap-1.5 text-[12px] leading-relaxed">
                  {line.pos && (
                    <span className={`font-mono text-[10px] font-semibold ${fgMuted}`}>
                      {line.pos}
                    </span>
                  )}
                  <span className={darkSurface ? "text-white/80" : "text-[var(--fg)]/85"}>
                    {line.text}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Personal study note (full mode) */}
      {!compact && onSaveNote && (
        <div className="space-y-1 pt-0.5">
          <div className="flex items-center justify-between text-[11px]">
            <span className={`font-medium ${fgMuted}`}>
              {isZh ? "我的笔记" : "Study Note"}
            </span>
            {noteSaved && (
              <span className="text-[10px] text-emerald-500">
                {isZh ? "已保存" : "Saved"}
              </span>
            )}
          </div>
          <div className="flex gap-1.5">
            <input
              type="text"
              value={noteDraft}
              onChange={(e) => setNoteDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  onSaveNote(noteDraft);
                  setNoteSaved(true);
                  window.setTimeout(() => setNoteSaved(false), 1500);
                }
              }}
              placeholder={
                isZh
                  ? "记录助记词、例句或论文用法，回车保存..."
                  : "Add a mnemonic or example sentence, press Enter..."
              }
              className={`min-w-0 flex-1 rounded-md border px-2.5 py-1.5 text-xs focus:border-[var(--accent)] focus:outline-none ${borderCls} ${subtleBg} ${fgPrimary}`}
            />
            <button
              type="button"
              onClick={() => {
                onSaveNote(noteDraft);
                setNoteSaved(true);
                window.setTimeout(() => setNoteSaved(false), 1500);
              }}
              className={`rounded-md border px-2.5 py-1 text-xs font-medium cursor-pointer ${borderCls} ${subtleBg} hover:border-[var(--accent)]/60`}
            >
              {isZh ? "保存" : "Save"}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

function SpeakerIcon({ active }: { active: boolean }) {
  return (
    <svg
      className={`h-3.5 w-3.5 ${active ? "animate-pulse" : ""}`}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.1"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
      <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
      <path d="M19.07 4.93a10 10 0 0 1 0 14.14" />
    </svg>
  );
}
