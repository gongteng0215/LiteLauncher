import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";

interface LongCaptureProgress {
  active: boolean;
  autoScroll: boolean;
  width: number;
  height: number;
  frames: number;
  status: string;
}

export default function LongControlsApp() {
  const [progress, setProgress] = useState<LongCaptureProgress>({
    active: true,
    autoScroll: false,
    width: 0,
    height: 0,
    frames: 1,
    status: "capturing",
  });
  const [busy, setBusy] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const busyRef = useRef(false);

  const isZh = navigator.language.toLowerCase().startsWith("zh");

  const finish = (action: "edit" | "copy" | "save") => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setErrorMsg(null);
    invoke<string | null>("litesnap_long_finish", { action })
      .catch((e) => setErrorMsg(String(e)))
      .finally(() => {
        busyRef.current = false;
        setBusy(false);
      });
  };

  useEffect(() => {
    const syncStatus = () => {
      setErrorMsg(null);
      invoke<LongCaptureProgress>("litesnap_long_status")
        .then((p) => setProgress(p))
        .catch(() => {});
    };
    syncStatus();

    const unlisten = listen<LongCaptureProgress>("litesnap:long-progress", (e) => {
      setProgress(e.payload);
    });

    const onVisibility = () => {
      if (!document.hidden) syncStatus();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        invoke("litesnap_long_cancel").catch(() => {});
      } else if (e.ctrlKey && e.key.toLowerCase() === "s") {
        e.preventDefault();
        finish("save");
      } else if (e.ctrlKey && e.key.toLowerCase() === "c") {
        e.preventDefault();
        finish("copy");
      } else if (e.key === "Enter") {
        e.preventDefault();
        finish("copy");
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("focus", syncStatus);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      unlisten.then((u) => u()).catch(() => {});
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("focus", syncStatus);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, []);

  const toggleAuto = () => {
    invoke<LongCaptureProgress>("litesnap_long_set_auto_scroll", {
      enabled: !progress.autoScroll,
    })
      .then((p) => setProgress(p))
      .catch(() => {});
  };

  const cancel = () => {
    invoke("litesnap_long_cancel").catch(() => {});
  };

  const statusNote =
    progress.status === "reached-end"
      ? isZh
        ? "已到底"
        : "End"
      : progress.status === "limit"
        ? isZh
          ? "达上限"
          : "Max"
        : progress.frames <= 1
          ? isZh
            ? "滚轮上下滚动"
            : "Scroll up/down"
          : "";

  return (
    <div
      className="flex h-full w-full items-center justify-between gap-2 rounded-[8px] border border-[#9d63ff]/50 bg-[#1a1624] px-3 text-xs text-[#f8fafc] select-none"
    >
      <div data-tauri-drag-region className="flex flex-1 items-center gap-2 min-w-0 h-full cursor-move">
        <span
          className={`h-2 w-2 shrink-0 rounded-full ${
            progress.autoScroll ? "bg-[#34c759] animate-pulse" : "bg-[#9d63ff]"
          }`}
        />
        <span className="font-mono text-[11px] truncate">
          {errorMsg
            ? errorMsg
            : `${progress.frames} ${isZh ? "帧" : "f"} · ${progress.width}×${progress.height}${statusNote ? ` · ${statusNote}` : ""}`}
        </span>
      </div>

      <div className="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          disabled={busy}
          onClick={toggleAuto}
          className={`rounded px-2 py-1 text-[11px] font-medium cursor-pointer ${
            progress.autoScroll
              ? "bg-amber-500/25 text-amber-200 hover:bg-amber-500/35"
              : "bg-white/10 text-white hover:bg-white/20"
          }`}
        >
          {progress.autoScroll ? (isZh ? "暂停滚" : "Pause") : isZh ? "自动滚" : "Auto"}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => finish("edit")}
          className="rounded bg-white/10 px-2 py-1 text-[11px] font-medium text-white hover:bg-white/20 cursor-pointer"
        >
          {isZh ? "编辑" : "Edit"}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => finish("save")}
          title={isZh ? "保存到文件并复制 (Ctrl+S)" : "Save to file & copy (Ctrl+S)"}
          className="rounded bg-white/10 px-2 py-1 text-[11px] font-medium text-white hover:bg-white/20 cursor-pointer"
        >
          {isZh ? "保存" : "Save"}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={() => finish("copy")}
          title={isZh ? "复制到剪贴板 (Enter)" : "Copy to clipboard (Enter)"}
          className="rounded bg-[#9d63ff] px-2.5 py-1 text-[11px] font-semibold text-white hover:opacity-90 cursor-pointer"
        >
          {isZh ? "复制" : "Copy"}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={cancel}
          title={isZh ? "取消 (Esc)" : "Cancel (Esc)"}
          className="rounded px-1.5 py-1 text-[11px] text-[#ff6b6b] hover:bg-red-500/20 cursor-pointer"
        >
          ✕
        </button>
      </div>
    </div>
  );
}
