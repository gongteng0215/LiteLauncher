import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useState } from "react";
import { applyHostTheme } from "./sdkBridge";
import type { AppSettings } from "../types";

interface ReminderRecord {
  id: string;
  pluginId: string;
  noteId: string;
  title: string;
  body: string;
  dueAtMs: number;
  fireAtMs: number;
  firedAtMs?: number | null;
  snoozeUntilMs?: number | null;
  status: string;
  priority: "normal" | "urgent" | "critical" | string;
  playSound: boolean;
  metaJson: string;
}

function playSoftChime() {
  try {
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const notes = [587.33, 880.0, 1174.66]; // D5 - A5 - D6 pleasant bright chime
    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "triangle";
      osc.frequency.value = freq;
      const start = ctx.currentTime + idx * 0.11;
      gain.gain.setValueAtTime(0.0001, start);
      gain.gain.exponentialRampToValueAtTime(0.14, start + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, start + 0.42);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(start);
      osc.stop(start + 0.46);
    });
    window.setTimeout(() => {
      ctx.close().catch(() => {});
    }, 1200);
  } catch {
    // Ignore audio errors when device is muted/unavailable.
  }
}

function formatDueBadge(dueAtMs: number, nowMs: number): { text: string; overdue: boolean } {
  if (!dueAtMs) return { text: "定时提醒", overdue: false };
  const diff = dueAtMs - nowMs;
  const abs = Math.abs(diff);
  const mins = Math.floor(abs / 60_000);
  const hours = Math.floor(mins / 60);
  const days = Math.floor(hours / 24);

  if (diff < -60_000) {
    if (days >= 1) return { text: `已逾期 ${days} 天 ${hours % 24} 小时`, overdue: true };
    if (hours >= 1) return { text: `已逾期 ${hours} 小时 ${mins % 60} 分`, overdue: true };
    return { text: `已逾期 ${Math.max(1, mins)} 分钟`, overdue: true };
  }
  if (diff <= 60_000) {
    return { text: "就在现在截止", overdue: true };
  }
  if (days >= 1) return { text: `距截止 ${days} 天 ${hours % 24} 小时`, overdue: false };
  if (hours >= 1) return { text: `距截止 ${hours} 小时 ${mins % 60} 分`, overdue: false };
  return { text: `距截止 ${Math.max(1, mins)} 分钟`, overdue: false };
}

function formatDateTime(ms: number): string {
  if (!ms) return "";
  try {
    return new Date(ms).toLocaleString("zh-CN", {
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    });
  } catch {
    return "";
  }
}

export default function ReminderAlertApp() {
  const [alerts, setAlerts] = useState<ReminderRecord[]>([]);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [muted, setMuted] = useState(false);

  const loadAlerts = useCallback((shouldPlaySound = false) => {
    invoke<ReminderRecord[]>("reminders_get_active")
      .then((list) => {
        setAlerts(list);
        if (shouldPlaySound && !muted && list.some((a) => a.playSound)) {
          playSoftChime();
        }
      })
      .catch(() => {});
  }, [muted]);

  useEffect(() => {
    invoke<AppSettings>("get_settings")
      .then((s) => applyHostTheme(s.theme, s.accent))
      .catch(() => applyHostTheme("dark", "#9d63ff"));
    loadAlerts(true);

    const timer = window.setInterval(() => setNowMs(Date.now()), 30_000);
    const unlisten = listen<{ playSound?: boolean }>("reminders:updated", (ev) => {
      loadAlerts(Boolean(ev.payload?.playSound));
    });

    return () => {
      window.clearInterval(timer);
      unlisten.then((u) => u()).catch(() => {});
    };
  }, [loadAlerts]);

  const handleSnooze = (id: string, minutes: number) => {
    invoke("reminders_snooze", { id, minutes })
      .then(() => loadAlerts(false))
      .catch(() => {});
  };

  const handleComplete = (id: string) => {
    invoke("reminders_complete", { id })
      .then(() => loadAlerts(false))
      .catch(() => {});
  };

  const handleDismiss = (id: string) => {
    invoke("reminders_dismiss", { id })
      .then(() => loadAlerts(false))
      .catch(() => {});
  };

  const handleOpen = (rec: ReminderRecord) => {
    invoke("widgets_open_main_plugin", {
      pluginId: rec.pluginId,
      noteId: rec.noteId || "",
    }).catch(() => {});
  };

  const handleClose = () => {
    invoke("reminders_close_alert").catch(() => {});
  };

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--bg)] text-[var(--fg)] shadow-2xl">
      {/* Draggable header */}
      <div
        onMouseDown={(e) => {
          if ((e.target as HTMLElement).closest("button")) return;
          getCurrentWindow().startDragging().catch(() => {});
        }}
        className="flex cursor-move items-center justify-between border-b border-[var(--border)] bg-[var(--surface)] px-3.5 py-2.5 select-none"
      >
        <div className="flex items-center gap-2">
          <span className="flex h-6 w-6 items-center justify-center rounded-lg bg-[var(--accent-soft)] text-[var(--accent)]">
            <svg className="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
              <path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9" />
              <path d="M10.3 21a1.94 1.94 0 0 0 3.4 0" />
            </svg>
          </span>
          <span className="text-xs font-bold tracking-wide">LiteLauncher Air · 排期提醒</span>
          <span className="rounded-full bg-[var(--accent)] px-1.5 py-0.5 text-[10px] font-bold text-white">
            {alerts.length}
          </span>
        </div>
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setMuted((m) => !m)}
            title={muted ? "取消静音" : "静音"}
            className="rounded px-1.5 py-1 text-[11px] text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
          >
            {muted ? "静音中" : "铃声"}
          </button>
          <button
            type="button"
            onClick={handleClose}
            title="稍后查看（隐藏窗口）"
            className="rounded px-1.5 py-1 text-xs text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
          >
            ✕
          </button>
        </div>
      </div>

      {/* Alert cards list */}
      <div className="flex-1 space-y-2.5 overflow-y-auto p-3">
        {alerts.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-xs text-[var(--fg-muted)]">
            <div>所有提醒已处理完毕</div>
            <button
              type="button"
              onClick={handleClose}
              className="rounded-md bg-[var(--accent)] px-3 py-1 text-xs font-medium text-white cursor-pointer"
            >
              关闭窗口
            </button>
          </div>
        ) : (
          alerts.map((a) => {
            const due = formatDueBadge(a.dueAtMs, nowMs);
            const barCls =
              due.overdue || a.priority === "critical"
                ? "bg-rose-500"
                : a.priority === "urgent"
                ? "bg-amber-400"
                : "bg-[var(--accent)]";
            return (
              <div
                key={a.id}
                className="relative overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--surface)] p-3 pl-4"
              >
                <div className={`absolute inset-y-0 left-0 w-1 ${barCls}`} />
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="truncate text-[13px] font-bold">{a.title}</div>
                    {a.body && (
                      <div className="mt-1 whitespace-pre-wrap text-[11.5px] leading-relaxed text-[var(--fg-muted)]">
                        {a.body}
                      </div>
                    )}
                  </div>
                  <button
                    type="button"
                    onClick={() => handleDismiss(a.id)}
                    title="忽略此提醒"
                    className="shrink-0 text-[11px] text-[var(--fg-muted)] hover:text-[var(--fg)] cursor-pointer"
                  >
                    忽略
                  </button>
                </div>

                <div className="mt-2 flex items-center justify-between text-[10.5px]">
                  <span
                    className={`rounded-full px-2 py-0.5 font-semibold ${
                      due.overdue
                        ? "bg-rose-500/20 text-rose-300"
                        : "bg-amber-500/20 text-amber-300"
                    }`}
                  >
                    {due.text}
                  </span>
                  {a.dueAtMs > 0 && (
                    <span className="font-mono text-[var(--fg-muted)]">
                      DDL: {formatDateTime(a.dueAtMs)}
                    </span>
                  )}
                </div>

                <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => handleComplete(a.id)}
                    className="rounded-md bg-[var(--accent)] px-2.5 py-1 text-[11px] font-semibold text-white hover:opacity-90 cursor-pointer"
                  >
                    ✓ 已完成
                  </button>
                  <button
                    type="button"
                    onClick={() => handleSnooze(a.id, 15)}
                    className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 text-[11px] hover:border-[var(--accent)] cursor-pointer"
                  >
                    推迟 15分
                  </button>
                  <button
                    type="button"
                    onClick={() => handleSnooze(a.id, 60)}
                    className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 text-[11px] hover:border-[var(--accent)] cursor-pointer"
                  >
                    1小时
                  </button>
                  <button
                    type="button"
                    onClick={() => handleSnooze(a.id, 24 * 60)}
                    className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2 py-1 text-[11px] hover:border-[var(--accent)] cursor-pointer"
                  >
                    明天
                  </button>
                  <button
                    type="button"
                    onClick={() => handleOpen(a)}
                    className="ml-auto rounded-md border border-[var(--border)] px-2 py-1 text-[11px] text-[var(--accent)] hover:bg-[var(--accent-soft)] cursor-pointer"
                  >
                    查看 →
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
