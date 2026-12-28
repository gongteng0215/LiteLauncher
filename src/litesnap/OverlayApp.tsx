import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { DictionaryCard } from "../components/DictionaryCard";
import type { DictionaryEntry } from "../dictionary/utils";
import {
  ANNOTATION_COLORS,
  type Annotation,
  annotationBounds,
  type AnnotationHandle,
  DEFAULT_TOOL_WIDTHS,
  drawAnnotation,
  type DrawToolKind,
  hitTestAnnotation,
  hitTestAnnotationRadius,
  resizeAnnotation,
  toolBrushRadiusImg,
  type ToolKind,
  translateAnnotation,
} from "./annotations";

interface CaptureMeta {
  x: number;
  y: number;
  width: number;
  height: number;
  mode: string;
  seq: number;
  windowRects: Rect[];
}

interface OcrResult {
  text: string;
  language: string;
  lines: string[];
}

interface OcrTranslateResult {
  ocr: OcrResult;
  translate: {
    sourceText: string;
    translatedText: string;
    provider: string;
    targetLang: string;
  };
  dictionaryEntry?: DictionaryEntry | null;
}

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

type HandleKind = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";

function normalizeRect(x1: number, y1: number, x2: number, y2: number): Rect {
  return {
    x: Math.round(Math.min(x1, x2)),
    y: Math.round(Math.min(y1, y2)),
    w: Math.round(Math.abs(x2 - x1)),
    h: Math.round(Math.abs(y2 - y1)),
  };
}

function rgbToHex(r: number, g: number, b: number): string {
  return (
    "#" +
    [r, g, b]
      .map((v) => v.toString(16).padStart(2, "0"))
      .join("")
      .toUpperCase()
  );
}

const SVG_BASE =
  "w-[17px] h-[17px] fill-none stroke-current stroke-[2] [stroke-linecap:round] [stroke-linejoin:round]";

const TOOL_ITEMS: { id: ToolKind; zh: string; en: string; icon: ReactNode }[] = [
  {
    id: "select",
    zh: "选择 / 移动标注",
    en: "Select / Move",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <path d="m5 4 6 16 2.5-6.5L20 11Z" />
      </svg>
    ),
  },
  {
    id: "rect",
    zh: "矩形",
    en: "Rectangle",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <rect x="4" y="6" width="16" height="12" rx="1.5" />
      </svg>
    ),
  },
  {
    id: "ellipse",
    zh: "椭圆",
    en: "Ellipse",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <ellipse cx="12" cy="12" rx="8" ry="6" />
      </svg>
    ),
  },
  {
    id: "line",
    zh: "直线",
    en: "Line",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <path d="M5 19 19 5" />
      </svg>
    ),
  },
  {
    id: "arrow",
    zh: "箭头",
    en: "Arrow",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <path d="M5 19 17.5 6.5" />
        <path d="M10 6.5h7.5V14" />
      </svg>
    ),
  },
  {
    id: "pen",
    zh: "画笔",
    en: "Pen",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <path d="M4 20c2-1 3-2 4-4 1.5-3 4-9 8-12 2 1 3 2 4 4-3 4-9 6.5-12 8-2 1-3 2-4 4Z" />
      </svg>
    ),
  },
  {
    id: "highlight",
    zh: "荧光笔",
    en: "Highlighter",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <path d="M5 15 15 5l4 4L9 19H5Z" />
        <path d="M4 20h8" />
      </svg>
    ),
  },
  {
    id: "text",
    zh: "文字",
    en: "Text",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <path d="M5 6h14" />
        <path d="M12 6v13" />
      </svg>
    ),
  },
  {
    id: "step",
    zh: "序号",
    en: "Number",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <circle cx="12" cy="12" r="8.5" />
        <path d="M10.5 10 12 8.5v7" />
        <path d="M10 15.5h4" />
      </svg>
    ),
  },
  {
    id: "mosaic",
    zh: "马赛克",
    en: "Mosaic",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <path d="M4 4h6v6H4Z" />
        <path d="M14 4h6v6h-6Z" />
        <path d="M4 14h6v6H4Z" />
        <path d="M14 14h3v3h-3Z" />
        <path d="M18 14h2v2h-2Z" />
        <path d="M14 18h2v2h-2Z" />
        <path d="M18 18h2v2h-2Z" />
      </svg>
    ),
  },
  {
    id: "blur",
    zh: "模糊",
    en: "Blur",
    icon: (
      <svg viewBox="0 0 24 24" className="w-[17px] h-[17px] fill-current">
        <circle cx="12" cy="12" r="3" />
        <circle cx="12" cy="12" r="7" opacity="0.55" />
        <circle cx="12" cy="12" r="10" opacity="0.28" />
      </svg>
    ),
  },
  {
    id: "eraser",
    zh: "橡皮擦（擦除标注）",
    en: "Eraser",
    icon: (
      <svg viewBox="0 0 24 24" className={SVG_BASE}>
        <path d="m7 21-4.3-4.3a2.4 2.4 0 0 1 0-3.4l9.6-9.6a2.4 2.4 0 0 1 3.4 0l5.6 5.6a2.4 2.4 0 0 1 0 3.4L13 21Z" />
        <path d="M22 21H7" />
        <path d="m5 11 9 9" />
      </svg>
    ),
  },
];

const TOOL_WIDTHS_STORAGE_KEY = "litesnap_tool_widths_v1";

function loadCachedToolWidths(): Record<DrawToolKind, number> {
  try {
    const raw = localStorage.getItem(TOOL_WIDTHS_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<Record<DrawToolKind, number>>;
      return { ...DEFAULT_TOOL_WIDTHS, ...parsed };
    }
  } catch (_) {}
  return { ...DEFAULT_TOOL_WIDTHS };
}

function isBrushPreviewTool(tool: ToolKind): tool is "pen" | "highlight" | "mosaic" | "blur" | "eraser" {
  return (
    tool === "pen" ||
    tool === "highlight" ||
    tool === "mosaic" ||
    tool === "blur" ||
    tool === "eraser"
  );
}

function isMeaningfulDrag(ann: Annotation): boolean {
  if (ann.tool === "mosaic" || ann.tool === "blur") {
    return (ann.points?.length ?? 0) >= 1;
  }
  if (ann.points && ann.points.length > 0) {
    let total = 0;
    for (let i = 1; i < ann.points.length; i++) {
      total += Math.hypot(
        ann.points[i].x - ann.points[i - 1].x,
        ann.points[i].y - ann.points[i - 1].y
      );
      if (total >= 3) return true;
    }
    return false;
  }
  return Math.hypot(ann.x2 - ann.x1, ann.y2 - ann.y1) >= 4;
}

export default function OverlayApp() {
  const [meta, setMeta] = useState<CaptureMeta | null>(null);
  const [mode, setMode] = useState<"capture" | "picker" | "editor">("capture");
  const [sel, setSel] = useState<Rect | null>(null);
  const [isDragging, setIsDragging] = useState(false);
  const [tool, setTool] = useState<ToolKind>("select");
  const [color, setColor] = useState<string>("#ff3b30");
  const [filled, setFilled] = useState(false);
  const [toolWidths, setToolWidths] = useState<Record<DrawToolKind, number>>(loadCachedToolWidths);
  const [annotations, setAnnotations] = useState<Annotation[]>([]);
  const [undoStack, setUndoStack] = useState<Annotation[][]>([]);
  const [redoStack, setRedoStack] = useState<Annotation[][]>([]);
  const [selectedAnnId, setSelectedAnnId] = useState<number | null>(null);
  const [textEditor, setTextEditor] = useState<{
    x: number;
    y: number;
    maxWidth: number;
    value: string;
    editId: number | null;
    openedAt: number;
  } | null>(null);
  const [hideNativeCursor, setHideNativeCursor] = useState(false);
  const [ocrState, setOcrState] = useState<{
    loading: boolean;
    title: string;
    text: string;
    sourceText?: string;
    badge: string;
    error: string | null;
    dictionaryEntry?: DictionaryEntry | null;
  } | null>(null);
  const [banner, setBanner] = useState<string | null>(null);

  const bgCanvasRef = useRef<HTMLCanvasElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const dimContainerRef = useRef<HTMLDivElement>(null);
  const dimTopRef = useRef<HTMLDivElement>(null);
  const dimBottomRef = useRef<HTMLDivElement>(null);
  const dimLeftRef = useRef<HTMLDivElement>(null);
  const dimRightRef = useRef<HTMLDivElement>(null);
  const selBoxRef = useRef<HTMLDivElement>(null);
  const sizePillRef = useRef<HTMLDivElement>(null);
  const loupeBoxRef = useRef<HTMLDivElement>(null);
  const loupeRef = useRef<HTMLCanvasElement>(null);
  const loupeSwatchRef = useRef<HTMLSpanElement>(null);
  const loupeHexRef = useRef<HTMLSpanElement>(null);
  const brushPreviewRef = useRef<HTMLDivElement>(null);
  const textInputRef = useRef<HTMLTextAreaElement>(null);
  const sourceCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const sourceCtxRef = useRef<CanvasRenderingContext2D | null>(null);
  const sourcePixelsRef = useRef<ImageData | null>(null);
  const pixelProbeRef = useRef<{ canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D } | null>(null);
  const canvasRectRef = useRef<DOMRect | null>(null);
  const canvasHasPaintRef = useRef(false);
  const annRafRef = useRef<number | null>(null);
  const latestSeqRef = useRef(0);
  const nextIdRef = useRef(1);
  const stepCounterRef = useRef(1);
  const recentQuickAnnsRef = useRef<{ id: number; time: number; x: number; y: number }[]>([]);

  // Live state mirrors so pointer moves update GPU-composited DOM refs with ZERO React re-renders.
  const metaRef = useRef<CaptureMeta | null>(null);
  const modeRef = useRef<"capture" | "picker" | "editor">("capture");
  const selRef = useRef<Rect | null>(null);
  const hoverRectRef = useRef<Rect | null>(null);
  const isDraggingRef = useRef(false);
  const toolRef = useRef<ToolKind>("select");
  const annotationsRef = useRef<Annotation[]>([]);
  const draftAnnRef = useRef<Annotation | null>(null);
  const selectedAnnIdRef = useRef<number | null>(null);
  const textEditorRef = useRef<typeof textEditor>(null);
  const ocrStateRef = useRef<typeof ocrState>(null);
  const cursorRef = useRef<{ x: number; y: number; hex: string; rgb: string } | null>(null);
  const hideNativeCursorRef = useRef(false);

  metaRef.current = meta;
  modeRef.current = mode;
  toolRef.current = tool;
  annotationsRef.current = annotations;
  selectedAnnIdRef.current = selectedAnnId;
  textEditorRef.current = textEditor;
  ocrStateRef.current = ocrState;

  const dragRef = useRef<
    | { kind: "new-sel"; startX: number; startY: number; snapCandidate: Rect | null }
    | { kind: "move-sel"; startX: number; startY: number; orig: Rect; moved: boolean }
    | { kind: "resize-sel"; handle: HandleKind; startX: number; startY: number; orig: Rect }
    | { kind: "draw-ann"; ann: Annotation; startX: number; startY: number }
    | {
        kind: "move-ann";
        annId: number;
        startX: number;
        startY: number;
        lastX: number;
        lastY: number;
        moved: boolean;
        pushedUndo: boolean;
      }
    | {
        kind: "resize-ann";
        annId: number;
        handle: AnnotationHandle;
        orig: Annotation;
        origBounds: Rect;
        pushedUndo: boolean;
      }
    | { kind: "erase"; pushedUndo: boolean }
    | null
  >(null);

  const isZh = navigator.language.toLowerCase().startsWith("zh");

  const hideLoupeDom = useCallback(() => {
    if (loupeBoxRef.current) {
      loupeBoxRef.current.style.display = "none";
    }
  }, []);

  const hideBrushPreviewDom = useCallback(() => {
    if (brushPreviewRef.current) {
      brushPreviewRef.current.style.display = "none";
    }
    if (hideNativeCursorRef.current) {
      hideNativeCursorRef.current = false;
      setHideNativeCursor(false);
    }
  }, []);

  const applySelectionDom = useCallback((box: Rect | null) => {
    const dimCont = dimContainerRef.current;
    const dimTop = dimTopRef.current;
    const dimBottom = dimBottomRef.current;
    const dimLeft = dimLeftRef.current;
    const dimRight = dimRightRef.current;
    const selBox = selBoxRef.current;
    const sizePill = sizePillRef.current;
    const curMeta = metaRef.current;
    const curMode = modeRef.current;

    if (!dimCont || !dimTop || !dimBottom || !dimLeft || !dimRight || !selBox || !sizePill) return;

    if (curMode !== "capture" || !curMeta) {
      dimCont.style.display = "none";
      selBox.style.display = "none";
      sizePill.style.display = "none";
      return;
    }

    dimCont.style.display = "block";
    const rect = canvasRectRef.current ?? canvasRef.current?.getBoundingClientRect() ?? null;
    if (rect && rect.width > 0 && rect.height > 0) {
      canvasRectRef.current = rect;
    }

    if (!box || box.w < 2 || box.h < 2 || !rect || rect.width <= 0 || rect.height <= 0) {
      dimTop.style.cssText = "position:fixed;top:0;left:0;right:0;bottom:0;display:block;";
      dimBottom.style.display = "none";
      dimLeft.style.display = "none";
      dimRight.style.display = "none";
      selBox.style.display = "none";
      sizePill.style.display = "none";
      return;
    }

    const sx = rect.width / curMeta.width;
    const sy = rect.height / curMeta.height;
    const left = Math.round(rect.left + box.x * sx);
    const top = Math.round(rect.top + box.y * sy);
    const right = Math.round(rect.left + (box.x + box.w) * sx);
    const bottom = Math.round(rect.top + (box.y + box.h) * sy);
    const w = Math.max(0, right - left);
    const h = Math.max(0, bottom - top);

    dimTop.style.cssText = `position:fixed;top:0;left:0;right:0;height:${Math.max(0, top)}px;display:block;`;
    dimBottom.style.cssText = `position:fixed;top:${bottom}px;left:0;right:0;bottom:0;display:block;`;
    dimLeft.style.cssText = `position:fixed;top:${top}px;left:0;width:${Math.max(0, left)}px;height:${h}px;display:block;`;
    dimRight.style.cssText = `position:fixed;top:${top}px;left:${right}px;right:0;height:${h}px;display:block;`;

    selBox.style.display = "block";
    selBox.style.left = `${left}px`;
    selBox.style.top = `${top}px`;
    selBox.style.width = `${w}px`;
    selBox.style.height = `${h}px`;

    if (box.w >= 6 && box.h >= 6) {
      sizePill.style.display = "block";
      sizePill.style.left = `${Math.max(6, left)}px`;
      sizePill.style.top = `${Math.max(6, top - 30)}px`;
      sizePill.textContent = `${box.w} × ${box.h}`;
    } else {
      sizePill.style.display = "none";
    }
  }, []);

  const resetSession = useCallback(() => {
    if (annRafRef.current !== null) {
      cancelAnimationFrame(annRafRef.current);
      annRafRef.current = null;
    }
    selRef.current = null;
    hoverRectRef.current = null;
    isDraggingRef.current = false;
    draftAnnRef.current = null;
    cursorRef.current = null;
    setSel(null);
    setIsDragging(false);
    setTool("select");
    setAnnotations([]);
    setUndoStack([]);
    setRedoStack([]);
    setSelectedAnnId(null);
    setTextEditor(null);
    setOcrState(null);
    setBanner(null);
    hideLoupeDom();
    hideBrushPreviewDom();
    applySelectionDom(null);
    stepCounterRef.current = 1;
    recentQuickAnnsRef.current = [];
    dragRef.current = null;
  }, [applySelectionDom, hideLoupeDom, hideBrushPreviewDom]);

  const ensureSourceCanvas = useCallback((): {
    canvas: HTMLCanvasElement;
    ctx: CanvasRenderingContext2D;
  } | null => {
    if (sourceCanvasRef.current && sourceCtxRef.current) {
      return { canvas: sourceCanvasRef.current, ctx: sourceCtxRef.current };
    }
    const bg = bgCanvasRef.current;
    if (!bg || bg.width === 0 || bg.height === 0) return null;
    const off = document.createElement("canvas");
    off.width = bg.width;
    off.height = bg.height;
    const octx = off.getContext("2d", { willReadFrequently: true });
    if (!octx) return null;
    octx.drawImage(bg, 0, 0);
    sourceCanvasRef.current = off;
    sourceCtxRef.current = octx;
    return { canvas: off, ctx: octx };
  }, []);

  const ensureSourcePixels = useCallback((): ImageData | null => {
    if (sourcePixelsRef.current) return sourcePixelsRef.current;
    const src = ensureSourceCanvas();
    if (!src) return null;
    try {
      const data = src.ctx.getImageData(0, 0, src.canvas.width, src.canvas.height);
      sourcePixelsRef.current = data;
      return data;
    } catch (_) {
      return null;
    }
  }, [ensureSourceCanvas]);

  const loadFrame = useCallback(
    async (incomingMeta?: CaptureMeta) => {
      resetSession();
      try {
        const m =
          incomingMeta ?? (await invoke<CaptureMeta | null>("litesnap_get_frame_meta"));
        if (!m) return;
        latestSeqRef.current = m.seq;
        const bytes = await invoke<ArrayBuffer>("litesnap_get_frame_bytes");
        if (!bytes || bytes.byteLength < 54 || latestSeqRef.current !== m.seq) return;

        const blob = new Blob([bytes], { type: "image/bmp" });
        const bitmap = await createImageBitmap(blob);
        if (latestSeqRef.current !== m.seq) {
          bitmap.close();
          return;
        }

        // Draw the frozen desktop screenshot ONCE to the GPU-backed static background canvas.
        // Interactive drags only touch the transparent top overlay canvas (zero 20MB texture re-uploads!).
        const bg = bgCanvasRef.current;
        if (bg) {
          if (bg.width !== bitmap.width || bg.height !== bitmap.height) {
            bg.width = bitmap.width;
            bg.height = bitmap.height;
          }
          const bgCtx = bg.getContext("2d");
          bgCtx?.drawImage(bitmap, 0, 0);
        }
        bitmap.close();
        // Lazily create CPU pixel canvas only when color-picker or mosaic needs pixel readback.
        sourceCanvasRef.current = null;
        sourceCtxRef.current = null;
        sourcePixelsRef.current = null;
        canvasRectRef.current = null;

        const canvas = canvasRef.current;
        if (canvas) {
          if (canvas.width !== m.width || canvas.height !== m.height) {
            canvas.width = m.width;
            canvas.height = m.height;
          }
          const ctx = canvas.getContext("2d");
          ctx?.clearRect(0, 0, canvas.width, canvas.height);
          canvasHasPaintRef.current = false;
        }

        metaRef.current = m;
        setMeta(m);
        const nextMode =
          m.mode === "picker" ? "picker" : m.mode === "editor" ? "editor" : "capture";
        modeRef.current = nextMode;
        setMode(nextMode);
        if (nextMode === "editor") {
          const fullSel = { x: 0, y: 0, w: m.width, h: m.height };
          selRef.current = fullSel;
          setSel(fullSel);
        }
        applySelectionDom(null);
        // Wait for 2 animation frames so Chromium commits the fresh canvas to DWM BEFORE showing!
        const targetSeq = m.seq;
        requestAnimationFrame(() => {
          if (canvasRef.current) {
            canvasRectRef.current = canvasRef.current.getBoundingClientRect();
          }
          applySelectionDom(nextMode === "capture" ? selRef.current : null);
          requestAnimationFrame(() => {
            if (latestSeqRef.current === targetSeq) {
              invoke("litesnap_overlay_ready", { seq: targetSeq }).catch(() => {});
            }
          });
        });
      } catch (_) {
        // Ignore if pre-warmed overlay mounted before first capture.
      }
    },
    [resetSession, applySelectionDom]
  );

  useEffect(() => {
    invoke<Partial<Record<DrawToolKind, number>>>("litesnap_get_tool_widths")
      .then((saved) => {
        if (saved && Object.keys(saved).length > 0) {
          setToolWidths((prev) => {
            const merged = { ...prev, ...saved };
            try {
              localStorage.setItem(TOOL_WIDTHS_STORAGE_KEY, JSON.stringify(merged));
            } catch (_) {}
            return merged;
          });
        }
      })
      .catch(() => {});

    loadFrame();
    const p = listen<CaptureMeta>("litesnap:frame-ready", (event) => {
      loadFrame(event.payload);
    });
    return () => {
      p.then((u) => u()).catch(() => {});
    };
  }, [loadFrame]);

  // Focus text editor reliably on the animation frame after mount.
  useEffect(() => {
    if (!textEditor) return;
    const id = requestAnimationFrame(() => {
      const el = textInputRef.current;
      if (el) {
        el.focus();
        el.setSelectionRange(el.value.length, el.value.length);
        el.style.height = "auto";
        el.style.height = `${el.scrollHeight}px`;
      }
    });
    return () => cancelAnimationFrame(id);
  }, [textEditor?.openedAt]);

  // Auto-grow textarea height as wrapped/manual lines change.
  useEffect(() => {
    const el = textInputRef.current;
    if (!el || !textEditor) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [textEditor?.value, textEditor?.maxWidth, toolWidths.text]);

  const refreshCanvasRect = useCallback((): DOMRect | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) {
      canvasRectRef.current = rect;
    }
    return canvasRectRef.current ?? rect;
  }, []);

  useEffect(() => {
    const onResize = () => {
      refreshCanvasRect();
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, [refreshCanvasRect]);

  useEffect(() => {
    canvasRectRef.current = null;
    const id = requestAnimationFrame(() => refreshCanvasRect());
    return () => cancelAnimationFrame(id);
  }, [meta, mode, refreshCanvasRect]);

  const toImgCoords = useCallback(
    (clientX: number, clientY: number) => {
      const curMeta = metaRef.current;
      const rect = canvasRectRef.current ?? refreshCanvasRect();
      if (!rect || !curMeta) return { x: clientX, y: clientY };
      const sx = curMeta.width / Math.max(1, rect.width);
      const sy = curMeta.height / Math.max(1, rect.height);
      return {
        x: Math.max(0, Math.min(curMeta.width, (clientX - rect.left) * sx)),
        y: Math.max(0, Math.min(curMeta.height, (clientY - rect.top) * sy)),
      };
    },
    [refreshCanvasRect]
  );

  const toCssCoords = useCallback(
    (ix: number, iy: number) => {
      const curMeta = metaRef.current;
      const rect = canvasRectRef.current ?? refreshCanvasRect();
      if (!rect || !curMeta) return { x: ix, y: iy };
      return {
        x: rect.left + (ix / curMeta.width) * rect.width,
        y: rect.top + (iy / curMeta.height) * rect.height,
      };
    },
    [refreshCanvasRect]
  );

  const cssScale = (() => {
    const rect = canvasRectRef.current;
    if (!rect || !meta || rect.width <= 0) return 1;
    return rect.width / meta.width;
  })();

  // Render ONLY annotations on the transparent canvas.
  // Scrim and selection box are pure GPU-composited DOM divs (0 canvas work during selection drag!).
  const renderOverlay = useCallback(
    (overrides?: {
      sel?: Rect | null;
      annotations?: Annotation[];
      draftAnn?: Annotation | null;
      selectedAnnId?: number | null;
    }) => {
      const canvas = canvasRef.current;
      const bg = bgCanvasRef.current;
      const curMeta = metaRef.current;
      if (!canvas || !bg || !curMeta) return;

      const curMode = modeRef.current;
      const curSel = overrides?.sel !== undefined ? overrides.sel : selRef.current;
      const curAnns = overrides?.annotations ?? annotationsRef.current;
      const curDraft = overrides?.draftAnn !== undefined ? overrides.draftAnn : draftAnnRef.current;
      const curSelAnnId =
        overrides?.selectedAnnId !== undefined ? overrides.selectedAnnId : selectedAnnIdRef.current;
      const editId = textEditorRef.current?.editId ?? null;

      const hasWork = curAnns.length > 0 || curDraft !== null;
      if (!hasWork) {
        if (canvasHasPaintRef.current) {
          const ctx = canvas.getContext("2d");
          ctx?.clearRect(0, 0, canvas.width, canvas.height);
          canvasHasPaintRef.current = false;
        }
        return;
      }

      if (canvas.width !== curMeta.width || canvas.height !== curMeta.height) {
        canvas.width = curMeta.width;
        canvas.height = curMeta.height;
      }
      const ctx = canvas.getContext("2d");
      if (!ctx) return;

      ctx.clearRect(0, 0, canvas.width, canvas.height);
      canvasHasPaintRef.current = true;

      const needsMosaic =
        curDraft?.tool === "mosaic" || curAnns.some((a) => a.tool === "mosaic");
      const srcPixels = needsMosaic ? ensureSourcePixels() : sourcePixelsRef.current;

      if (curMode === "editor") {
        for (const ann of curAnns) {
          if (editId === ann.id) continue;
          drawAnnotation(ctx, ann, bg, srcPixels, ann.id === curSelAnnId);
        }
        if (curDraft) {
          drawAnnotation(ctx, curDraft, bg, srcPixels, false);
        }
      } else if (curMode === "capture" && curSel && curSel.w >= 2 && curSel.h >= 2) {
        ctx.save();
        ctx.beginPath();
        ctx.rect(curSel.x, curSel.y, curSel.w, curSel.h);
        ctx.clip();
        for (const ann of curAnns) {
          if (editId === ann.id) continue;
          drawAnnotation(ctx, ann, bg, srcPixels, ann.id === curSelAnnId);
        }
        if (curDraft) {
          drawAnnotation(ctx, curDraft, bg, srcPixels, false);
        }
        ctx.restore();
      }
    },
    [ensureSourcePixels]
  );

  // Sync DOM scrim/selection and annotation canvas whenever React state commits.
  useEffect(() => {
    if (!isDraggingRef.current) {
      selRef.current = sel;
    }
    applySelectionDom(
      sel && sel.w >= 2 && sel.h >= 2 ? sel : !isDraggingRef.current ? hoverRectRef.current : null
    );
    renderOverlay();
  }, [meta, mode, sel, isDragging, annotations, selectedAnnId, textEditor?.editId, applySelectionDom, renderOverlay]);

  // Allow automatic monitor switching across screens only while idle (no active selection or drag).
  useEffect(() => {
    if (mode === "editor") return;
    const locked = isDragging || Boolean(sel && sel.w >= 2 && sel.h >= 2);
    invoke("litesnap_set_monitor_lock", { locked }).catch(() => {});
  }, [mode, isDragging, sel]);

  const exportCroppedPng = useCallback(
    (overrideAnnotations?: Annotation[], overrideSel?: Rect): string | null => {
      const bg = bgCanvasRef.current;
      const box = overrideSel ?? sel;
      if (!bg || bg.width === 0 || !box || box.w < 2 || box.h < 2) return null;
      const list = overrideAnnotations ?? annotations;
      const srcPixels = list.some((a) => a.tool === "mosaic")
        ? ensureSourcePixels()
        : sourcePixelsRef.current;
      const out = document.createElement("canvas");
      out.width = box.w;
      out.height = box.h;
      const ctx = out.getContext("2d");
      if (!ctx) return null;
      ctx.drawImage(bg, box.x, box.y, box.w, box.h, 0, 0, box.w, box.h);
      ctx.save();
      ctx.translate(-box.x, -box.y);
      for (const ann of list) {
        drawAnnotation(ctx, ann, bg, srcPixels, false);
      }
      ctx.restore();
      return out.toDataURL("image/png");
    },
    [sel, annotations, ensureSourcePixels]
  );

  const commitAnnotations = useCallback(
    (next: Annotation[] | ((prev: Annotation[]) => Annotation[])) => {
      setAnnotations((prev) => {
        const resolved = typeof next === "function" ? next(prev) : next;
        if (resolved === prev) return prev;
        setUndoStack((u) => [...u.slice(-49), prev]);
        setRedoStack([]);
        return resolved;
      });
    },
    []
  );

  const commitTextEditor = useCallback((): Annotation[] | null => {
    if (!textEditor) return null;
    const val = textEditor.value.replace(/\s+$/, "");
    let updated: Annotation[] = annotations;
    if (textEditor.editId !== null) {
      updated = val.trim()
        ? annotations.map((a) =>
            a.id === textEditor.editId
              ? { ...a, text: val, maxWidth: textEditor.maxWidth, color, width: toolWidths.text }
              : a
          )
        : annotations.filter((a) => a.id !== textEditor.editId);
      commitAnnotations(updated);
    } else if (val.trim()) {
      const next: Annotation = {
        id: nextIdRef.current++,
        tool: "text",
        color,
        width: toolWidths.text,
        x1: textEditor.x,
        y1: textEditor.y,
        x2: textEditor.x,
        y2: textEditor.y,
        text: val,
        maxWidth: textEditor.maxWidth,
      };
      updated = [...annotations, next];
      commitAnnotations(updated);
    }
    setTextEditor(null);
    return updated;
  }, [textEditor, annotations, color, toolWidths.text, commitAnnotations]);

  const handleClose = useCallback(() => {
    invoke("litesnap_close_overlay").catch(() => {});
  }, []);

  const handleCopy = useCallback(
    (overrideAnnotations?: Annotation[], overrideSel?: Rect) => {
      const committed = commitTextEditor();
      const dataUrl = exportCroppedPng(overrideAnnotations ?? committed ?? undefined, overrideSel);
      if (!dataUrl) return;
      invoke("litesnap_copy_image", { pngBase64: dataUrl }).catch((e) => setBanner(String(e)));
    },
    [commitTextEditor, exportCroppedPng]
  );

  const handleSave = useCallback(() => {
    const committed = commitTextEditor();
    const dataUrl = exportCroppedPng(committed ?? undefined);
    if (!dataUrl) return;
    invoke<string>("litesnap_save_image", { pngBase64: dataUrl }).catch((e) =>
      setBanner(String(e))
    );
  }, [commitTextEditor, exportCroppedPng]);

  const handlePin = useCallback(() => {
    const committed = commitTextEditor();
    const dataUrl = exportCroppedPng(committed ?? undefined);
    if (!dataUrl || !meta || !sel) return;
    invoke("litesnap_pin_image", {
      pngBase64: dataUrl,
      screenX: meta.x + sel.x,
      screenY: meta.y + sel.y,
    }).catch((e) => setBanner(String(e)));
  }, [commitTextEditor, exportCroppedPng, meta, sel]);

  const handleOcr = useCallback(() => {
    const committed = commitTextEditor();
    const dataUrl = exportCroppedPng(committed ?? undefined);
    if (!dataUrl) return;
    setOcrState({
      loading: true,
      title: isZh ? "WinRT OCR 识别结果" : "WinRT OCR Result",
      text: "",
      badge: "",
      error: null,
    });
    invoke<OcrResult>("litesnap_ocr", { pngBase64: dataUrl, language: null })
      .then((res) => {
        setOcrState({
          loading: false,
          title: isZh ? "WinRT OCR 识别结果" : "WinRT OCR Result",
          text: res.text,
          badge: res.language,
          error: null,
        });
      })
      .catch((err) => {
        setOcrState({
          loading: false,
          title: isZh ? "WinRT OCR 识别结果" : "WinRT OCR Result",
          text: "",
          badge: "",
          error: String(err),
        });
      });
  }, [commitTextEditor, exportCroppedPng, isZh]);

  const handleTranslate = useCallback(() => {
    const committed = commitTextEditor();
    const dataUrl = exportCroppedPng(committed ?? undefined);
    if (!dataUrl) return;
    setOcrState({
      loading: true,
      title: isZh ? "截图翻译" : "Screenshot Translate",
      text: "",
      badge: "",
      error: null,
    });
    invoke<OcrTranslateResult>("litesnap_ocr_translate", { pngBase64: dataUrl })
      .then((res) => {
        const isDict = Boolean(res.dictionaryEntry);
        setOcrState({
          loading: false,
          title: isDict
            ? isZh
              ? "离线词典 · 截图查词"
              : "Offline Dictionary"
            : isZh
              ? "截图翻译"
              : "Screenshot Translate",
          sourceText: res.ocr.text,
          text: res.translate.translatedText,
          badge: isDict
            ? "ECDICT 离线"
            : `${res.translate.provider} → ${res.translate.targetLang}`,
          error: null,
          dictionaryEntry: res.dictionaryEntry ?? null,
        });
      })
      .catch((err) => {
        setOcrState({
          loading: false,
          title: isZh ? "截图翻译" : "Screenshot Translate",
          text: "",
          badge: "",
          error: String(err),
        });
      });
  }, [commitTextEditor, exportCroppedPng, isZh]);

  const handleStartLong = useCallback(() => {
    if (!meta || !sel || sel.w < 32 || sel.h < 48) {
      setBanner(isZh ? "请先框选至少 32×48 的区域再开始长截图" : "Select at least 32×48 for long capture");
      return;
    }
    invoke("litesnap_start_long", {
      x: meta.x + sel.x,
      y: meta.y + sel.y,
      width: sel.w,
      height: sel.h,
    }).catch((e) => setBanner(String(e)));
  }, [meta, sel, isZh]);

  const handleUndo = useCallback(() => {
    setUndoStack((u) => {
      if (u.length === 0) return u;
      const previous = u[u.length - 1];
      setAnnotations((cur) => {
        setRedoStack((r) => [...r, cur]);
        return previous;
      });
      return u.slice(0, -1);
    });
  }, []);

  const handleRedo = useCallback(() => {
    setRedoStack((r) => {
      if (r.length === 0) return r;
      const next = r[r.length - 1];
      setAnnotations((cur) => {
        setUndoStack((u) => [...u.slice(-49), cur]);
        return next;
      });
      return r.slice(0, -1);
    });
  }, []);

  const handleDelete = useCallback(() => {
    commitAnnotations((prev) => {
      if (prev.length === 0) return prev;
      if (selectedAnnId !== null) {
        return prev.filter((a) => a.id !== selectedAnnId);
      }
      return prev.slice(0, -1);
    });
    setSelectedAnnId(null);
  }, [selectedAnnId, commitAnnotations]);

  const eraseAt = useCallback(
    (px: number, py: number, dragState: { pushedUndo: boolean }) => {
      const r = toolBrushRadiusImg("eraser", toolWidths.eraser);
      setAnnotations((prev) => {
        const hitAny = prev.some((a) => hitTestAnnotationRadius(a, px, py, r));
        if (!hitAny) return prev;
        if (!dragState.pushedUndo) {
          dragState.pushedUndo = true;
          setUndoStack((u) => [...u.slice(-49), prev]);
          setRedoStack([]);
        }
        return prev.filter((a) => !hitTestAnnotationRadius(a, px, py, r));
      });
    },
    [toolWidths.eraser]
  );

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (textEditor) {
        if (e.key === "Escape") {
          e.preventDefault();
          setTextEditor(null);
        }
        return;
      }

      if (e.key === "Escape") {
        e.preventDefault();
        if (ocrState) setOcrState(null);
        else handleClose();
        return;
      }

      if ((mode === "picker" || !sel) && e.key.toLowerCase() === "c" && cursorRef.current) {
        e.preventDefault();
        const c = cursorRef.current;
        invoke("litesnap_copy_color", { text: e.shiftKey ? c.rgb : c.hex }).catch(
          () => {}
        );
        return;
      }

      if (e.ctrlKey && e.key.toLowerCase() === "z") {
        e.preventDefault();
        handleUndo();
      } else if (e.ctrlKey && e.key.toLowerCase() === "y") {
        e.preventDefault();
        handleRedo();
      } else if (e.ctrlKey && e.key.toLowerCase() === "s" && sel) {
        e.preventDefault();
        handleSave();
      } else if (e.ctrlKey && e.key.toLowerCase() === "c" && sel) {
        e.preventDefault();
        handleCopy();
      } else if (e.key === "Enter" && sel) {
        e.preventDefault();
        handleCopy();
      } else if (e.key === "F3" && sel) {
        e.preventDefault();
        handlePin();
      } else if ((e.key === "Delete" || e.key === "Backspace") && selectedAnnId !== null) {
        e.preventDefault();
        handleDelete();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    textEditor,
    ocrState,
    mode,
    sel,
    selectedAnnId,
    handleClose,
    handleUndo,
    handleRedo,
    handleSave,
    handleCopy,
    handlePin,
    handleDelete,
  ]);

  // Update 11x11 pixel magnifier loupe + single-pixel color probe directly via DOM refs.
  // Never copies the full-screen canvas to CPU and triggers ZERO React re-renders!
  const updateLoupeDom = useCallback(
    (clientX: number, clientY: number) => {
      const bg = bgCanvasRef.current;
      const loupeBox = loupeBoxRef.current;
      const loupe = loupeRef.current;
      if (!bg || bg.width === 0 || !loupeBox || !loupe) return;

      const pt = toImgCoords(clientX, clientY);
      const ix = Math.max(0, Math.min(bg.width - 1, Math.floor(pt.x)));
      const iy = Math.max(0, Math.min(bg.height - 1, Math.floor(pt.y)));

      let probe = pixelProbeRef.current;
      if (!probe) {
        const c = document.createElement("canvas");
        c.width = 1;
        c.height = 1;
        const ctx = c.getContext("2d", { willReadFrequently: true });
        if (ctx) {
          probe = { canvas: c, ctx };
          pixelProbeRef.current = probe;
        }
      }
      let r = 0;
      let g = 0;
      let b = 0;
      if (sourcePixelsRef.current) {
        const px = sourcePixelsRef.current;
        const off = (iy * px.width + ix) * 4;
        r = px.data[off];
        g = px.data[off + 1];
        b = px.data[off + 2];
      } else if (probe) {
        probe.ctx.drawImage(bg, ix, iy, 1, 1, 0, 0, 1, 1);
        const d = probe.ctx.getImageData(0, 0, 1, 1).data;
        r = d[0];
        g = d[1];
        b = d[2];
      }

      const hex = rgbToHex(r, g, b);
      cursorRef.current = { x: ix, y: iy, hex, rgb: `rgb(${r}, ${g}, ${b})` };

      const w = 114;
      const h = 136;
      const left = clientX + 18 + w > window.innerWidth ? clientX - w - 14 : clientX + 18;
      const top = clientY + 18 + h > window.innerHeight ? clientY - h - 14 : clientY + 18;
      loupeBox.style.display = "block";
      loupeBox.style.transform = `translate3d(${Math.round(left)}px, ${Math.round(top)}px, 0)`;

      if (loupeSwatchRef.current) {
        loupeSwatchRef.current.style.backgroundColor = hex;
      }
      if (loupeHexRef.current) {
        loupeHexRef.current.textContent = hex;
      }

      const lctx = loupe.getContext("2d");
      if (lctx) {
        const grid = 11;
        const cell = 9;
        const size = grid * cell;
        if (loupe.width !== size || loupe.height !== size) {
          loupe.width = size;
          loupe.height = size;
        }
        lctx.imageSmoothingEnabled = false;
        lctx.fillStyle = "#0f172a";
        lctx.fillRect(0, 0, size, size);
        const half = Math.floor(grid / 2);
        lctx.drawImage(bg, ix - half, iy - half, grid, grid, 0, 0, size, size);
        lctx.strokeStyle = "rgba(255,255,255,0.22)";
        lctx.lineWidth = 1;
        for (let i = 1; i < grid; i++) {
          lctx.beginPath();
          lctx.moveTo(i * cell, 0);
          lctx.lineTo(i * cell, size);
          lctx.stroke();
          lctx.beginPath();
          lctx.moveTo(0, i * cell);
          lctx.lineTo(size, i * cell);
          lctx.stroke();
        }
        lctx.strokeStyle = "#9d63ff";
        lctx.lineWidth = 2;
        lctx.strokeRect(half * cell, half * cell, cell, cell);
      }
    },
    [toImgCoords]
  );

  const onCanvasMouseDown = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (e.button === 2) {
      e.preventDefault();
      if (textEditor) {
        setTextEditor(null);
      } else if (mode === "editor") {
        handleClose();
      } else if (sel) {
        resetSession();
      } else {
        handleClose();
      }
      return;
    }
    if (e.button !== 0) return;

    if (textEditor) {
      e.preventDefault();
      commitTextEditor();
      return;
    }

    const pt = toImgCoords(e.clientX, e.clientY);

    if (mode === "picker") {
      const c = cursorRef.current;
      if (c) {
        invoke("litesnap_copy_color", { text: e.shiftKey ? c.rgb : c.hex }).catch(
          () => {}
        );
      }
      return;
    }

    if (!sel) {
      const initialSel = { x: Math.round(pt.x), y: Math.round(pt.y), w: 0, h: 0 };
      dragRef.current = {
        kind: "new-sel",
        startX: pt.x,
        startY: pt.y,
        snapCandidate: hoverRectRef.current,
      };
      isDraggingRef.current = true;
      selRef.current = initialSel;
      invoke("litesnap_set_monitor_lock", { locked: true }).catch(() => {});
      hideLoupeDom();
      applySelectionDom(null);
      setIsDragging(true);
      return;
    }

    const insideSel =
      pt.x >= sel.x && pt.x <= sel.x + sel.w && pt.y >= sel.y && pt.y <= sel.y + sel.h;
    if (!insideSel) return;

    if (tool === "select") {
      const hit = hitTestAnnotation(annotations, pt.x, pt.y);
      if (hit) {
        setSelectedAnnId(hit.id);
        dragRef.current = {
          kind: "move-ann",
          annId: hit.id,
          startX: pt.x,
          startY: pt.y,
          lastX: pt.x,
          lastY: pt.y,
          moved: false,
          pushedUndo: false,
        };
        return;
      }
      setSelectedAnnId(null);
      if (mode === "editor") return;
      dragRef.current = {
        kind: "move-sel",
        startX: pt.x,
        startY: pt.y,
        orig: { ...sel },
        moved: false,
      };
      return;
    }

    if (tool === "eraser") {
      e.preventDefault();
      const stateRef = { kind: "erase" as const, pushedUndo: false };
      dragRef.current = stateRef;
      setIsDragging(true);
      eraseAt(pt.x, pt.y, stateRef);
      return;
    }

    if (tool === "step") {
      e.preventDefault();
      const id = nextIdRef.current++;
      const ann: Annotation = {
        id,
        tool: "step",
        color,
        width: toolWidths.step,
        x1: pt.x,
        y1: pt.y,
        x2: pt.x,
        y2: pt.y,
        stepNum: stepCounterRef.current++,
      };
      recentQuickAnnsRef.current.push({ id, time: Date.now(), x: pt.x, y: pt.y });
      if (recentQuickAnnsRef.current.length > 8) recentQuickAnnsRef.current.shift();
      commitAnnotations((prev) => [...prev, ann]);
      return;
    }

    if (tool === "text") {
      // Critical: prevent canvas mousedown default from stealing focus away from the new textarea!
      e.preventDefault();
      if (e.detail >= 2) return;
      const hit = hitTestAnnotation(annotations, pt.x, pt.y);
      const now = Date.now();
      const pad = 8;
      if (hit && hit.tool === "text") {
        const maxW = Math.max(48, sel.x + sel.w - hit.x1 - pad);
        setTextEditor({
          x: hit.x1,
          y: hit.y1,
          maxWidth: hit.maxWidth ?? maxW,
          value: hit.text ?? "",
          editId: hit.id,
          openedAt: now,
        });
      } else {
        const minComfortableW = Math.min(Math.max(48, sel.w - pad * 2), 180);
        const startX = Math.max(
          sel.x + pad,
          Math.min(pt.x, sel.x + sel.w - minComfortableW - pad)
        );
        const maxW = Math.max(48, sel.x + sel.w - startX - pad);
        setTextEditor({
          x: startX,
          y: Math.max(sel.y + 4, pt.y),
          maxWidth: maxW,
          value: "",
          editId: null,
          openedAt: now,
        });
      }
      return;
    }

    e.preventDefault();
    const newAnn: Annotation = {
      id: nextIdRef.current++,
      tool,
      color,
      width: toolWidths[tool],
      filled: tool === "rect" || tool === "ellipse" ? filled : false,
      x1: pt.x,
      y1: pt.y,
      x2: pt.x,
      y2: pt.y,
      points:
        tool === "pen" || tool === "highlight" || tool === "mosaic" || tool === "blur"
          ? [{ x: pt.x, y: pt.y }]
          : undefined,
    };
    draftAnnRef.current = newAnn;
    dragRef.current = { kind: "draw-ann", ann: newAnn, startX: pt.x, startY: pt.y };
    isDraggingRef.current = true;
    setIsDragging(true);
    renderOverlay({ draftAnn: newAnn });
  };

  const findWindowRectAt = useCallback(
    (ix: number, iy: number): Rect | null => {
      const curMeta = metaRef.current;
      if (!curMeta || !curMeta.windowRects || curMeta.windowRects.length === 0) return null;
      for (const r of curMeta.windowRects) {
        if (ix >= r.x && ix <= r.x + r.w && iy >= r.y && iy <= r.y + r.h) {
          return r;
        }
      }
      return null;
    },
    []
  );

  const scheduleAnnotationPaint = useCallback(() => {
    if (annRafRef.current === null) {
      annRafRef.current = requestAnimationFrame(() => {
        annRafRef.current = null;
        renderOverlay();
      });
    }
  }, [renderOverlay]);

  const onMouseMove = useCallback(
    (e: React.MouseEvent) => {
      const clientX = e.clientX;
      const clientY = e.clientY;
      const pt = toImgCoords(clientX, clientY);
      const curMeta = metaRef.current;
      const curMode = modeRef.current;
      const curSel = selRef.current;
      const d = dragRef.current;

      if (curMode === "picker" || (!curSel && !d)) {
        updateLoupeDom(clientX, clientY);
      }

      // Live brush / eraser / step preview updated directly via DOM transform (0 React re-renders).
      const curTool = toolRef.current;
      const wantsBrush =
        Boolean(curSel && !textEditorRef.current && !ocrStateRef.current) &&
        (isBrushPreviewTool(curTool) || curTool === "step");
      if (wantsBrush && curSel) {
        const inside =
          pt.x >= curSel.x &&
          pt.x <= curSel.x + curSel.w &&
          pt.y >= curSel.y &&
          pt.y <= curSel.y + curSel.h;
        if (inside) {
          if (brushPreviewRef.current) {
            brushPreviewRef.current.style.display = "flex";
            brushPreviewRef.current.style.transform = `translate3d(${Math.round(clientX)}px, ${Math.round(clientY)}px, 0) translate(-50%, -50%)`;
          }
          if (!hideNativeCursorRef.current) {
            hideNativeCursorRef.current = true;
            setHideNativeCursor(true);
          }
        } else {
          hideBrushPreviewDom();
        }
      } else if (hideNativeCursorRef.current) {
        hideBrushPreviewDom();
      }

      if (curMode === "capture" && !curSel && !d) {
        const hit = findWindowRectAt(pt.x, pt.y);
        const prev = hoverRectRef.current;
        const changed =
          Boolean(prev) !== Boolean(hit) ||
          (prev &&
            hit &&
            (prev.x !== hit.x || prev.y !== hit.y || prev.w !== hit.w || prev.h !== hit.h));
        if (changed) {
          hoverRectRef.current = hit;
          applySelectionDom(hit);
        }
      }

      if (!d || !curMeta) return;

      if (d.kind === "new-sel") {
        const nextSel = normalizeRect(d.startX, d.startY, pt.x, pt.y);
        selRef.current = nextSel;
        applySelectionDom(nextSel);
      } else if (d.kind === "move-sel") {
        const dx = Math.round(pt.x - d.startX);
        const dy = Math.round(pt.y - d.startY);
        if (!d.moved && Math.hypot(dx, dy) < 4) return;
        if (!d.moved) {
          d.moved = true;
          isDraggingRef.current = true;
          setIsDragging(true);
        }
        const nx = Math.max(0, Math.min(curMeta.width - d.orig.w, d.orig.x + dx));
        const ny = Math.max(0, Math.min(curMeta.height - d.orig.h, d.orig.y + dy));
        const nextSel = { x: nx, y: ny, w: d.orig.w, h: d.orig.h };
        selRef.current = nextSel;
        applySelectionDom(nextSel);
        if (annotationsRef.current.length > 0) {
          scheduleAnnotationPaint();
        }
      } else if (d.kind === "resize-sel") {
        let x1 = d.orig.x;
        let y1 = d.orig.y;
        let x2 = d.orig.x + d.orig.w;
        let y2 = d.orig.y + d.orig.h;
        if (d.handle.includes("w")) x1 = pt.x;
        if (d.handle.includes("e")) x2 = pt.x;
        if (d.handle.includes("n")) y1 = pt.y;
        if (d.handle.includes("s")) y2 = pt.y;
        const nextSel = normalizeRect(x1, y1, x2, y2);
        selRef.current = nextSel;
        applySelectionDom(nextSel);
        if (annotationsRef.current.length > 0) {
          scheduleAnnotationPaint();
        }
      } else if (d.kind === "draw-ann") {
        const updated: Annotation = d.ann.points
          ? { ...d.ann, x2: pt.x, y2: pt.y, points: [...d.ann.points, { x: pt.x, y: pt.y }] }
          : { ...d.ann, x2: pt.x, y2: pt.y };
        d.ann = updated;
        draftAnnRef.current = updated;
        scheduleAnnotationPaint();
      } else if (d.kind === "move-ann") {
        if (!d.moved && Math.hypot(pt.x - d.startX, pt.y - d.startY) < 4) return;
        if (!d.moved) {
          d.moved = true;
          isDraggingRef.current = true;
          setIsDragging(true);
        }
        const dx = pt.x - d.lastX;
        const dy = pt.y - d.lastY;
        d.lastX = pt.x;
        d.lastY = pt.y;
        setAnnotations((prev) => {
          if (!d.pushedUndo) {
            d.pushedUndo = true;
            setUndoStack((u) => [...u.slice(-49), prev]);
            setRedoStack([]);
          }
          const next = prev.map((a) => (a.id === d.annId ? translateAnnotation(a, dx, dy) : a));
          annotationsRef.current = next;
          scheduleAnnotationPaint();
          return next;
        });
      } else if (d.kind === "resize-ann") {
        const resized = resizeAnnotation(d.orig, d.origBounds, d.handle, pt.x, pt.y);
        setAnnotations((prev) => {
          if (!d.pushedUndo) {
            d.pushedUndo = true;
            setUndoStack((u) => [...u.slice(-49), prev]);
            setRedoStack([]);
          }
          const next = prev.map((a) => (a.id === d.annId ? resized : a));
          annotationsRef.current = next;
          scheduleAnnotationPaint();
          return next;
        });
      } else if (d.kind === "erase") {
        eraseAt(pt.x, pt.y, d);
      }
    },
    [toImgCoords, updateLoupeDom, hideBrushPreviewDom, findWindowRectAt, applySelectionDom, scheduleAnnotationPaint, eraseAt]
  );

  const finishDrag = useCallback(() => {
    if (annRafRef.current !== null) {
      cancelAnimationFrame(annRafRef.current);
      annRafRef.current = null;
    }

    const d = dragRef.current;
    dragRef.current = null;
    isDraggingRef.current = false;
    setIsDragging(false);
    if (!d) return;

    if (d.kind === "new-sel") {
      const cur = selRef.current;
      let finalSel: Rect | null = null;
      if (cur && cur.w >= 6 && cur.h >= 6) {
        finalSel = { ...cur };
      } else if (d.snapCandidate && d.snapCandidate.w >= 6 && d.snapCandidate.h >= 6) {
        finalSel = { ...d.snapCandidate };
      }
      selRef.current = finalSel;
      applySelectionDom(finalSel ?? hoverRectRef.current);
      setSel(finalSel);
    } else if (d.kind === "move-sel" || d.kind === "resize-sel") {
      const finalSel = selRef.current ? { ...selRef.current } : null;
      applySelectionDom(finalSel);
      setSel(finalSel);
      if (annotationsRef.current.length > 0) {
        renderOverlay({ sel: finalSel });
      }
    } else if (d.kind === "draw-ann") {
      const completed = d.ann;
      draftAnnRef.current = null;
      if (isMeaningfulDrag(completed)) {
        if (
          (completed.tool === "mosaic" || completed.tool === "blur") &&
          Math.hypot(completed.x2 - d.startX, completed.y2 - d.startY) < 6
        ) {
          recentQuickAnnsRef.current.push({
            id: completed.id,
            time: Date.now(),
            x: d.startX,
            y: d.startY,
          });
          if (recentQuickAnnsRef.current.length > 8) recentQuickAnnsRef.current.shift();
        }
        commitAnnotations((prev) => [...prev, completed]);
      } else {
        renderOverlay({ draftAnn: null });
      }
    }
  }, [applySelectionDom, commitAnnotations, renderOverlay]);

  useEffect(() => {
    window.addEventListener("mouseup", finishDrag);
    return () => {
      window.removeEventListener("mouseup", finishDrag);
      if (annRafRef.current !== null) {
        cancelAnimationFrame(annRafRef.current);
        annRafRef.current = null;
      }
    };
  }, [finishDrag]);

  const selectedAnn =
    selectedAnnId !== null ? annotations.find((a) => a.id === selectedAnnId) ?? null : null;

  const activeStyleTool: DrawToolKind | null =
    tool !== "select" ? tool : selectedAnn ? selectedAnn.tool : null;

  const activeStrokeWidth =
    tool !== "select"
      ? toolWidths[tool]
      : selectedAnn
        ? selectedAnn.width
        : 3;

  const activeColor = tool !== "select" ? color : selectedAnn?.color ?? color;
  const activeFilled = tool !== "select" ? filled : Boolean(selectedAnn?.filled);

  const setActiveStrokeWidth = (val: number) => {
    if (tool === "select" && selectedAnn) {
      commitAnnotations((prev) =>
        prev.map((a) => (a.id === selectedAnn.id ? { ...a, width: val } : a))
      );
      return;
    }
    if (tool === "select") return;
    setToolWidths((prev) => {
      const next = { ...prev, [tool]: val };
      try {
        localStorage.setItem(TOOL_WIDTHS_STORAGE_KEY, JSON.stringify(next));
      } catch (_) {}
      invoke("litesnap_set_tool_widths", { widths: next }).catch(() => {});
      return next;
    });
  };

  const applyColor = (hex: string) => {
    setColor(hex);
    if (tool === "select" && selectedAnn) {
      commitAnnotations((prev) =>
        prev.map((a) => (a.id === selectedAnn.id ? { ...a, color: hex } : a))
      );
    }
  };

  const applyToggleFilled = () => {
    if (tool === "select" && selectedAnn) {
      commitAnnotations((prev) =>
        prev.map((a) => (a.id === selectedAnn.id ? { ...a, filled: !a.filled } : a))
      );
      return;
    }
    setFilled((v) => !v);
  };

  const selCss =
    sel && sel.w >= 6 && sel.h >= 6
      ? (() => {
          const tl = toCssCoords(sel.x, sel.y);
          const br = toCssCoords(sel.x + sel.w, sel.y + sel.h);
          return { x: tl.x, y: tl.y, w: br.x - tl.x, h: br.y - tl.y };
        })()
      : null;

  const toolbarPos = (() => {
    if (mode === "editor") {
      const tbW = Math.min(720, window.innerWidth - 20);
      const tbH = activeStyleTool ? 84 : 42;
      return {
        left: Math.max(10, Math.round((window.innerWidth - tbW) / 2)),
        top: Math.max(10, window.innerHeight - tbH - 18),
      };
    }
    if (!selCss) return null;
    const tbW = Math.min(720, window.innerWidth - 20);
    const tbH = activeStyleTool ? 84 : 42;
    const left = Math.max(10, Math.min(window.innerWidth - tbW - 10, selCss.x + selCss.w - tbW));
    let top = selCss.y + selCss.h + 10;
    if (top + tbH > window.innerHeight - 10) {
      top = selCss.y - tbH - 10;
    }
    if (top < 10) {
      top = Math.max(
        10,
        Math.min(window.innerHeight - tbH - 10, selCss.y + selCss.h - tbH - 10)
      );
    }
    return { left, top };
  })();

  const handles: { kind: HandleKind; style: React.CSSProperties; cursor: string }[] =
    mode !== "editor" && selCss
      ? [
        { kind: "nw", style: { left: selCss.x - 7, top: selCss.y - 7 }, cursor: "nwse-resize" },
        { kind: "n", style: { left: selCss.x + selCss.w / 2 - 7, top: selCss.y - 7 }, cursor: "ns-resize" },
        { kind: "ne", style: { left: selCss.x + selCss.w - 7, top: selCss.y - 7 }, cursor: "nesw-resize" },
        { kind: "e", style: { left: selCss.x + selCss.w - 7, top: selCss.y + selCss.h / 2 - 7 }, cursor: "ew-resize" },
        { kind: "se", style: { left: selCss.x + selCss.w - 7, top: selCss.y + selCss.h - 7 }, cursor: "nwse-resize" },
        { kind: "s", style: { left: selCss.x + selCss.w / 2 - 7, top: selCss.y + selCss.h - 7 }, cursor: "ns-resize" },
        { kind: "sw", style: { left: selCss.x - 7, top: selCss.y + selCss.h - 7 }, cursor: "nesw-resize" },
        { kind: "w", style: { left: selCss.x - 7, top: selCss.y + selCss.h / 2 - 7 }, cursor: "ew-resize" },
      ]
    : [];

  const annHandles: {
    handle: AnnotationHandle;
    left: number;
    top: number;
    cursor: string;
    isEndpoint?: boolean;
  }[] = (() => {
    if (!selectedAnn || !sel || textEditor) return [];
    if (selectedAnn.tool === "line" || selectedAnn.tool === "arrow") {
      const p1 = toCssCoords(selectedAnn.x1, selectedAnn.y1);
      const p2 = toCssCoords(selectedAnn.x2, selectedAnn.y2);
      return [
        { handle: "start", left: p1.x - 7, top: p1.y - 7, cursor: "crosshair", isEndpoint: true },
        { handle: "end", left: p2.x - 7, top: p2.y - 7, cursor: "crosshair", isEndpoint: true },
      ];
    }
    const b = annotationBounds(selectedAnn);
    const tl = toCssCoords(b.x - 4, b.y - 4);
    const br = toCssCoords(b.x + b.w + 4, b.y + b.h + 4);
    const w = br.x - tl.x;
    const h = br.y - tl.y;
    const list: { handle: AnnotationHandle; left: number; top: number; cursor: string }[] = [
      { handle: "nw", left: tl.x - 7, top: tl.y - 7, cursor: "nwse-resize" },
      { handle: "ne", left: br.x - 7, top: tl.y - 7, cursor: "nesw-resize" },
      { handle: "se", left: br.x - 7, top: br.y - 7, cursor: "nwse-resize" },
      { handle: "sw", left: tl.x - 7, top: br.y - 7, cursor: "nesw-resize" },
    ];
    if (selectedAnn.tool !== "step") {
      list.push(
        { handle: "n", left: tl.x + w / 2 - 7, top: tl.y - 7, cursor: "ns-resize" },
        { handle: "s", left: tl.x + w / 2 - 7, top: br.y - 7, cursor: "ns-resize" },
        { handle: "w", left: tl.x - 7, top: tl.y + h / 2 - 7, cursor: "ew-resize" },
        { handle: "e", left: br.x - 7, top: tl.y + h / 2 - 7, cursor: "ew-resize" }
      );
    }
    return list;
  })();

  const brushDiameterCss =
    tool !== "select"
      ? Math.max(8, Math.round(toolBrushRadiusImg(tool, activeStrokeWidth) * 2 * cssScale))
      : 12;

  const iconBtnCls =
    "inline-flex h-[30px] w-[30px] items-center justify-center rounded-[4px] text-[#f0f0f0] transition-colors hover:bg-white/12 disabled:opacity-35 cursor-pointer";

  const editorCanvasStyle: React.CSSProperties | undefined =
    mode === "editor" && meta
      ? (() => {
          const maxW = Math.max(240, window.innerWidth - 64);
          const scale = Math.min(1, maxW / meta.width);
          return {
            width: `${Math.round(meta.width * scale)}px`,
            height: `${Math.round(meta.height * scale)}px`,
          };
        })()
      : undefined;

  return (
    <div
      className={
        mode === "editor"
          ? "fixed inset-0 overflow-auto bg-[rgba(10,12,18,0.92)] p-6 pb-28 select-none flex justify-center items-start"
          : "fixed inset-0 overflow-hidden select-none bg-[#0a0f16]"
      }
      onScroll={mode === "editor" ? refreshCanvasRect : undefined}
      onMouseMove={onMouseMove}
      onMouseUp={finishDrag}
      onDoubleClick={(e) => {
        if (mode === "editor" && sel && sel.w >= 6 && sel.h >= 6 && !ocrState && e.target === e.currentTarget) {
          handleCopy();
        }
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <div
        className={
          mode === "editor"
            ? "relative shrink-0 border-2 border-[#9d63ff] shadow-2xl"
            : "relative h-full w-full"
        }
        style={editorCanvasStyle}
      >
        <canvas
          ref={bgCanvasRef}
          className="pointer-events-none block h-full w-full"
        />
        <canvas
          ref={canvasRef}
          onMouseDown={onCanvasMouseDown}
          onDoubleClick={(e) => {
            if (mode === "picker" || ocrState) return;
            const pt = toImgCoords(e.clientX, e.clientY);
            if (!sel || sel.w < 6 || sel.h < 6) {
              const snap = hoverRectRef.current ?? findWindowRectAt(pt.x, pt.y);
              if (snap && snap.w >= 6 && snap.h >= 6) {
                selRef.current = { ...snap };
                setSel({ ...snap });
                handleCopy(annotations, snap);
              }
              return;
            }
            const now = Date.now();
            const accidentalIds = new Set(
              recentQuickAnnsRef.current
                .filter((s) => now - s.time < 480 && Math.hypot(s.x - pt.x, s.y - pt.y) < 18)
                .map((s) => s.id)
            );
            if (accidentalIds.size > 0) {
              const cleaned = annotations.filter((a) => !accidentalIds.has(a.id));
              setAnnotations(cleaned);
              handleCopy(cleaned);
              return;
            }
            const hit = hitTestAnnotation(annotations, pt.x, pt.y);
            if (hit && hit.tool === "text") {
              const maxW = Math.max(48, sel.x + sel.w - hit.x1 - 8);
              setTextEditor({
                x: hit.x1,
                y: hit.y1,
                maxWidth: hit.maxWidth ?? maxW,
                value: hit.text ?? "",
                editId: hit.id,
                openedAt: now,
              });
              return;
            }
            if (textEditor && !textEditor.value.trim()) {
              setTextEditor(null);
            }
            if (!hit) {
              handleCopy();
            }
          }}
          className="absolute inset-0 block h-full w-full"
          style={{
            cursor: hideNativeCursor
              ? "none"
              : mode === "picker" || !sel
                ? "crosshair"
                : tool === "select"
                  ? mode === "editor"
                    ? "default"
                    : "move"
                  : tool === "text"
                    ? "text"
                    : "crosshair",
          }}
        />
      </div>

      {/* Pure GPU-composited scrim + selection border + size pill (0 canvas work / 0 React renders during drag) */}
      <div
        ref={dimContainerRef}
        className="pointer-events-none fixed inset-0 z-10"
        style={{ display: "none" }}
      >
        <div ref={dimTopRef} className="bg-[rgba(6,8,14,0.42)]" />
        <div ref={dimBottomRef} className="bg-[rgba(6,8,14,0.42)]" />
        <div ref={dimLeftRef} className="bg-[rgba(6,8,14,0.42)]" />
        <div ref={dimRightRef} className="bg-[rgba(6,8,14,0.42)]" />
      </div>
      <div
        ref={selBoxRef}
        className="pointer-events-none fixed z-15 border-2 border-[#9d63ff]"
        style={{ display: "none" }}
      />
      <div
        ref={sizePillRef}
        className="pointer-events-none fixed z-20 rounded-[4px] bg-black/72 px-2 py-1 font-mono text-[12px] text-[#f8fafc]"
        style={{ display: "none" }}
      />

      {/* Live brush / eraser / step cursor preview (moved via translate3d ref, 0 React re-renders) */}
      <div
        ref={brushPreviewRef}
        className={
          tool === "step"
            ? "pointer-events-none fixed left-0 top-0 z-25 items-center justify-center rounded-full border-2 border-white font-bold text-white opacity-80 shadow-md"
            : "pointer-events-none fixed left-0 top-0 z-25 items-center justify-center rounded-full"
        }
        style={
          tool === "step"
            ? {
                display: "none",
                width: brushDiameterCss,
                height: brushDiameterCss,
                backgroundColor: color,
                fontSize: Math.max(11, Math.round(brushDiameterCss * 0.52)),
                willChange: "transform",
              }
            : {
                display: "none",
                width: brushDiameterCss,
                height: brushDiameterCss,
                willChange: "transform",
                border:
                  tool === "eraser"
                    ? "1.5px dashed rgba(248, 250, 252, 0.95)"
                    : "1.5px solid rgba(248, 250, 252, 0.95)",
                boxShadow: "0 0 0 1px rgba(15, 23, 42, 0.75)",
                backgroundColor:
                  tool === "pen" || tool === "highlight"
                    ? `${color}28`
                    : tool === "eraser"
                      ? "rgba(255, 107, 107, 0.16)"
                      : "rgba(157, 99, 255, 0.14)",
              }
        }
      >
        {tool === "step" ? (
          stepCounterRef.current
        ) : (
          <span className="h-1 w-1 rounded-full bg-white shadow" />
        )}
      </div>

      {/* Top floating hint pill */}
      {!sel && !isDragging && (
        <div className="pointer-events-none fixed left-1/2 top-[18px] z-20 -translate-x-1/2 rounded-full border border-white/16 bg-[rgba(7,10,15,0.74)] px-3.5 py-2 text-[13px] text-[#eff6ff]">
          {mode === "picker"
            ? isZh
              ? "移动取色，左键或 C 复制 HEX，Shift+C 复制 RGB，Esc 取消。"
              : "Move to pick color · Click/C copy HEX · Shift+C RGB · Esc cancel"
            : isZh
              ? "移动自动识别窗口（单击选中）/ 拖拽框选，双击空白复制，Esc 取消。"
              : "Hover to detect window (click to snap) or drag · Double-click copies · Esc cancel"}
        </div>
      )}

      {/* 8 circular resize handles for screenshot selection (14px hit target) */}
      {sel &&
        !isDragging &&
        handles.map((h) => (
          <div
            key={h.kind}
            onMouseDown={(e) => {
              e.stopPropagation();
              const pt = toImgCoords(e.clientX, e.clientY);
              dragRef.current = {
                kind: "resize-sel",
                handle: h.kind,
                startX: pt.x,
                startY: pt.y,
                orig: { ...sel },
              };
              isDraggingRef.current = true;
              setIsDragging(true);
            }}
            className="fixed z-20 flex h-[14px] w-[14px] items-center justify-center"
            style={{ ...h.style, cursor: h.cursor }}
          >
            <span className="h-[9px] w-[9px] rounded-full border border-[#9d63ff] bg-[#f8fafc] shadow-sm" />
          </div>
        ))}

      {/* Interactive resize / endpoint handles for the selected annotation */}
      {selectedAnn &&
        annHandles.map((ah) => (
          <div
            key={ah.handle}
            onMouseDown={(e) => {
              e.stopPropagation();
              e.preventDefault();
              dragRef.current = {
                kind: "resize-ann",
                annId: selectedAnn.id,
                handle: ah.handle,
                orig: {
                  ...selectedAnn,
                  points: selectedAnn.points?.map((p) => ({ ...p })),
                },
                origBounds: annotationBounds(selectedAnn),
                pushedUndo: false,
              };
              isDraggingRef.current = true;
              setIsDragging(true);
            }}
            className="fixed z-24 flex h-[14px] w-[14px] items-center justify-center"
            style={{ left: ah.left, top: ah.top, cursor: ah.cursor }}
          >
            <span
              className={`h-[9px] w-[9px] border border-[#0e7490] bg-[#e0f2fe] shadow-[0_0_0_1px_rgba(2,6,23,0.72)] ${
                ah.isEndpoint ? "rounded-full" : "rounded-[2px]"
              }`}
            />
          </div>
        ))}

      {/* Color picker loupe (updated directly via refs, 0 React re-renders) */}
      <div
        ref={loupeBoxRef}
        className="pointer-events-none fixed left-0 top-0 z-30 w-[114px] rounded-[14px] border border-white/18 bg-[rgba(7,10,15,0.86)] p-[7px] shadow-2xl"
        style={{ display: "none", willChange: "transform" }}
      >
        <canvas
          ref={loupeRef}
          className="block h-[99px] w-[99px] rounded-[10px] [image-rendering:pixelated]"
        />
        <div className="mt-1.5 flex items-center justify-center gap-1.5 font-mono text-[11px] font-semibold text-[#f8fafc]">
          <span
            ref={loupeSwatchRef}
            className="h-2.5 w-2.5 rounded-[2px] border border-white/40"
          />
          <span ref={loupeHexRef}>#000000</span>
        </div>
      </div>

      {/* Inline text editor */}
      {textEditor && sel && (() => {
        const pos = toCssCoords(textEditor.x, textEditor.y);
        const fontSizeCss = Math.max(13, Math.round(Math.max(14, toolWidths.text * 4.5) * cssScale));
        const maxWidthCss = Math.max(60, Math.floor(textEditor.maxWidth * cssScale));
        const maxHeightCss = Math.max(
          fontSizeCss * 1.6,
          Math.floor((sel.y + sel.h - textEditor.y - 6) * cssScale)
        );
        return (
          <textarea
            ref={textInputRef}
            value={textEditor.value}
            onMouseDown={(e) => e.stopPropagation()}
            onDoubleClick={(e) => {
              e.stopPropagation();
              if (!textEditor.value.trim() && Date.now() - textEditor.openedAt < 500) {
                setTextEditor(null);
                handleCopy();
              }
            }}
            onChange={(e) => setTextEditor({ ...textEditor, value: e.target.value })}
            onBlur={() => {
              if (Date.now() - textEditor.openedAt < 220) return;
              commitTextEditor();
            }}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.nativeEvent.isComposing) return;
              if (e.key === "Enter" && e.ctrlKey) {
                e.preventDefault();
                commitTextEditor();
              } else if (e.key === "Escape") {
                e.preventDefault();
                setTextEditor(null);
              }
            }}
            rows={1}
            placeholder={
              isZh
                ? "输入文字（回车换行，点空白或 Ctrl+Enter 完成）"
                : "Type text (Enter newline, click outside or Ctrl+Enter done)"
            }
            className="fixed z-35 resize-none overflow-hidden rounded-[4px] border border-dashed border-[#9d63ff] bg-[rgba(15,23,42,0.68)] px-1.5 py-0.5 font-semibold leading-[1.28] focus:outline-none select-text whitespace-pre-wrap break-words"
            style={{
              left: pos.x,
              top: pos.y,
              width: `${maxWidthCss}px`,
              maxWidth: `${maxWidthCss}px`,
              maxHeight: `${maxHeightCss}px`,
              color,
              fontSize: `${fontSizeCss}px`,
              overflowWrap: "anywhere",
            }}
          />
        );
      })()}

      {/* Icon-based floating toolbar */}
      {toolbarPos && !isDragging && (
        <div
          onMouseDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
          onMouseEnter={hideBrushPreviewDom}
          className="fixed z-30 flex max-w-[calc(100vw-20px)] flex-col items-start gap-[6px]"
          style={{ left: toolbarPos.left, top: toolbarPos.top }}
        >
          {/* Main icon row */}
          <div className="flex flex-nowrap items-center gap-[2px] overflow-x-auto rounded-[6px] border border-white/10 bg-[rgba(45,45,45,0.96)] px-[6px] py-[4px] shadow-[0_8px_24px_rgba(0,0,0,0.35)]">
            <div className="flex items-center gap-[2px]">
              {TOOL_ITEMS.map((item) => {
                const active = tool === item.id;
                const title = isZh ? item.zh : item.en;
                return (
                  <button
                    key={item.id}
                    type="button"
                    title={title}
                    aria-label={title}
                    onClick={() => {
                      commitTextEditor();
                      setTool(item.id);
                    }}
                    className={`${iconBtnCls} ${
                      active ? "!bg-[rgba(157,99,255,0.32)] !text-[#c4a0ff]" : ""
                    }`}
                  >
                    {item.icon}
                  </button>
                );
              })}
            </div>

            <div className="mx-[4px] my-[4px] w-px self-stretch bg-white/16" />

            <div className="flex items-center gap-[2px]">
              <button
                type="button"
                title={isZh ? "撤销 (Ctrl+Z)" : "Undo (Ctrl+Z)"}
                aria-label="Undo"
                disabled={undoStack.length === 0}
                onClick={handleUndo}
                className={iconBtnCls}
              >
                <svg viewBox="0 0 24 24" className={SVG_BASE}>
                  <path d="M9 7 4 12l5 5" />
                  <path d="M4 12h11a5 5 0 0 1 0 10h-1" />
                </svg>
              </button>
              <button
                type="button"
                title={isZh ? "重做 (Ctrl+Y)" : "Redo (Ctrl+Y)"}
                aria-label="Redo"
                disabled={redoStack.length === 0}
                onClick={handleRedo}
                className={iconBtnCls}
              >
                <svg viewBox="0 0 24 24" className={SVG_BASE}>
                  <path d="m15 7 5 5-5 5" />
                  <path d="M20 12H9a5 5 0 0 0 0 10h1" />
                </svg>
              </button>
              <button
                type="button"
                title={isZh ? "删除标注" : "Delete Annotation"}
                aria-label="Delete"
                disabled={annotations.length === 0}
                onClick={handleDelete}
                className={iconBtnCls}
              >
                <svg viewBox="0 0 24 24" className={SVG_BASE}>
                  <path d="M5 7h14" />
                  <path d="M10 11v6" />
                  <path d="M14 11v6" />
                  <path d="M8 7l1 13h6l1-13" />
                  <path d="M9 7V4h6v3" />
                </svg>
              </button>
            </div>

            <div className="mx-[4px] my-[4px] w-px self-stretch bg-white/16" />

            <div className="flex items-center gap-[2px]">
              <button
                type="button"
                title={isZh ? "文字识别 (OCR)" : "OCR"}
                aria-label="OCR"
                onClick={handleOcr}
                className={iconBtnCls}
              >
                <svg viewBox="0 0 24 24" className={SVG_BASE}>
                  <path d="M4 8V5h3" />
                  <path d="M17 5h3v3" />
                  <path d="M20 16v3h-3" />
                  <path d="M7 19H4v-3" />
                  <path d="M8 9h5" />
                  <path d="M8 12h8" />
                  <path d="M8 15h6" />
                </svg>
              </button>
              <button
                type="button"
                title={isZh ? "截图翻译" : "Translate"}
                aria-label="Translate"
                onClick={handleTranslate}
                className={iconBtnCls}
              >
                <svg viewBox="0 0 24 24" className={SVG_BASE}>
                  <path d="m5 8 4 12" />
                  <path d="M7 8h6" />
                  <path d="M9 16h2" />
                  <path d="M14 8v12" />
                  <path d="M14 12h4" />
                  <path d="M18 16h-3" />
                </svg>
              </button>
              {mode === "capture" && (
                <button
                  type="button"
                  title={isZh ? "滚动长截图（手动/自动双向拼接）" : "Long Scrolling Capture"}
                  aria-label="Long Capture"
                  onClick={handleStartLong}
                  className={iconBtnCls}
                >
                  <svg viewBox="0 0 24 24" className={SVG_BASE}>
                    <rect x="6" y="3" width="12" height="18" rx="2" />
                    <path d="M12 7v10" />
                    <path d="m9.5 14.5 2.5 2.5 2.5-2.5" />
                  </svg>
                </button>
              )}
              <button
                type="button"
                title={isZh ? "贴图 (F3)" : "Pin (F3)"}
                aria-label="Pin"
                onClick={handlePin}
                className={iconBtnCls}
              >
                <svg viewBox="0 0 24 24" className={SVG_BASE}>
                  <path d="M9 4h6l-1 6 4 3H6l4-3-1-6Z" />
                  <path d="M12 13v7" />
                </svg>
              </button>
              <button
                type="button"
                title={isZh ? "保存 (Ctrl+S)" : "Save (Ctrl+S)"}
                aria-label="Save"
                onClick={handleSave}
                className={iconBtnCls}
              >
                <svg viewBox="0 0 24 24" className={SVG_BASE}>
                  <path d="M5 4h11l3 3v13H5Z" />
                  <path d="M8 4v5h7V4" />
                  <path d="M8 20v-6h8v6" />
                </svg>
              </button>
              <button
                type="button"
                title={isZh ? "取消 (Esc)" : "Cancel (Esc)"}
                aria-label="Cancel"
                onClick={handleClose}
                className={`${iconBtnCls} !text-[#ff6b6b] hover:!bg-[rgba(255,107,107,0.18)]`}
              >
                <svg viewBox="0 0 24 24" className={SVG_BASE}>
                  <path d="M6 6 18 18" />
                  <path d="M18 6 6 18" />
                </svg>
              </button>
              <button
                type="button"
                title={isZh ? "复制 (Enter)" : "Copy (Enter)"}
                aria-label="Copy"
                onClick={() => handleCopy()}
                className={`${iconBtnCls} !text-[#9d63ff] hover:!bg-[rgba(157,99,255,0.2)]`}
              >
                <svg viewBox="0 0 24 24" className={SVG_BASE}>
                  <path d="M9 9h10v10H9Z" />
                  <path d="M5 15V5h10" />
                </svg>
              </button>
            </div>
          </div>

          {/* Style sub-row (size preview dot + slider + colors + fill toggle) */}
          {activeStyleTool && (
            <div className="flex items-center gap-[8px] rounded-[6px] border border-white/10 bg-[rgba(45,45,45,0.96)] px-[8px] py-[6px] shadow-[0_8px_24px_rgba(0,0,0,0.35)]">
              <div className="flex items-center gap-2">
                <span className="flex h-5 w-5 items-center justify-center">
                  <span
                    className="rounded-full bg-[#f0f0f0]"
                    style={{
                      width: Math.max(4, Math.min(18, Math.round(activeStrokeWidth * 0.6 + 3))),
                      height: Math.max(4, Math.min(18, Math.round(activeStrokeWidth * 0.6 + 3))),
                    }}
                  />
                </span>
                <input
                  type="range"
                  min={1}
                  max={40}
                  value={activeStrokeWidth}
                  onChange={(e) => setActiveStrokeWidth(Number(e.target.value))}
                  className="h-1 w-[92px] cursor-pointer accent-[#9d63ff]"
                />
                <span className="w-8 text-right font-mono text-[11px] text-[#e2e8f0]">
                  {activeStrokeWidth}px
                </span>
              </div>

              {activeStyleTool !== "mosaic" &&
                activeStyleTool !== "blur" &&
                activeStyleTool !== "eraser" && (
                  <>
                    <div className="mx-[2px] w-px self-stretch bg-white/16" />
                    <div className="flex items-center gap-[6px]">
                      {ANNOTATION_COLORS.map((hex) => (
                        <button
                          key={hex}
                          type="button"
                          onClick={() => applyColor(hex)}
                          style={{ backgroundColor: hex }}
                          className={`h-[16px] w-[16px] rounded-[3px] border-2 cursor-pointer ${
                            activeColor === hex
                              ? "border-white shadow-[0_0_0_1px_rgba(0,0,0,0.45)]"
                              : "border-transparent shadow-[0_0_0_1px_rgba(0,0,0,0.35)]"
                          }`}
                        />
                      ))}
                    </div>
                  </>
                )}

              {(activeStyleTool === "rect" || activeStyleTool === "ellipse") && (
                <>
                  <div className="mx-[2px] w-px self-stretch bg-white/16" />
                  <button
                    type="button"
                    title={isZh ? "填充形状" : "Fill shape"}
                    aria-label="Fill"
                    onClick={applyToggleFilled}
                    className={`${iconBtnCls} !h-[24px] !w-[24px] ${
                      activeFilled ? "!bg-[rgba(157,99,255,0.32)] !text-[#c4a0ff]" : ""
                    }`}
                  >
                    <svg viewBox="0 0 24 24" className="h-[15px] w-[15px] fill-current">
                      <rect x="4" y="6" width="16" height="12" rx="1.5" />
                    </svg>
                  </button>
                </>
              )}
            </div>
          )}
        </div>
      )}

      {/* OCR / Translate result card */}
      {ocrState && (
        <div
          onMouseDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
          className="fixed right-6 top-6 z-40 w-96 max-w-[90vw] space-y-2.5 rounded-xl border border-[#9d63ff]/50 bg-[rgba(30,26,38,0.96)] p-4 text-xs text-white shadow-2xl"
        >
          <div className="flex items-center justify-between">
            <div className="font-semibold">
              {ocrState.title}
              {ocrState.badge && (
                <span className="ml-2 rounded bg-white/10 px-1.5 py-0.5 font-mono text-[10px] text-purple-200">
                  {ocrState.badge}
                </span>
              )}
            </div>
            <button
              type="button"
              onClick={() => setOcrState(null)}
              className="text-white/60 hover:text-white cursor-pointer"
            >
              ✕
            </button>
          </div>
          {ocrState.loading ? (
            <div className="py-6 text-center text-white/70">
              {isZh ? "正在处理..." : "Processing..."}
            </div>
          ) : ocrState.error ? (
            <div className="rounded bg-red-500/20 p-2.5 text-red-200">{ocrState.error}</div>
          ) : ocrState.dictionaryEntry ? (
            <div className="space-y-3">
              <div className="max-h-[340px] overflow-y-auto pr-1">
                <DictionaryCard
                  entry={ocrState.dictionaryEntry}
                  isZh={isZh}
                  compact
                  darkSurface
                  onCopy={(text) => {
                    invoke("litesnap_copy_color", { text }).catch(() => {});
                  }}
                />
              </div>
              <div className="flex justify-end gap-2 border-t border-white/10 pt-2">
                <button
                  type="button"
                  onClick={() => {
                    const entry = ocrState.dictionaryEntry!;
                    const clean = entry.translation.replace(/\\n/g, "\n");
                    const text = entry.phonetic
                      ? `${entry.word} /${entry.phonetic}/\n${clean}`
                      : `${entry.word}\n${clean}`;
                    invoke("litesnap_copy_color", { text }).catch(() => {});
                  }}
                  className="rounded-md bg-[#9d63ff] px-3 py-1.5 font-medium text-white hover:opacity-90 cursor-pointer"
                >
                  {isZh ? "复制词条并关闭" : "Copy & Close"}
                </button>
              </div>
            </div>
          ) : (
            <>
              {ocrState.sourceText && (
                <div className="max-h-24 overflow-y-auto rounded-lg border border-white/10 bg-black/25 p-2 text-[11px] text-white/70 select-text whitespace-pre-wrap">
                  {ocrState.sourceText}
                </div>
              )}
              <textarea
                readOnly
                value={ocrState.text || (isZh ? "未识别到文字" : "No text detected")}
                rows={6}
                className="w-full select-text rounded-lg border border-white/15 bg-black/40 p-2.5 text-xs text-white focus:outline-none"
              />
              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => {
                    invoke("litesnap_copy_color", { text: ocrState.text }).catch(() => {});
                  }}
                  disabled={!ocrState.text}
                  className="rounded-md bg-[#9d63ff] px-3 py-1.5 font-medium text-white hover:opacity-90 disabled:opacity-40 cursor-pointer"
                >
                  {isZh ? "复制结果并关闭" : "Copy & Close"}
                </button>
              </div>
            </>
          )}
        </div>
      )}

      {banner && (
        <div className="fixed left-1/2 top-5 z-50 -translate-x-1/2 rounded-lg bg-red-600 px-3 py-1.5 text-xs text-white shadow-lg">
          {banner}
        </div>
      )}
    </div>
  );
}
