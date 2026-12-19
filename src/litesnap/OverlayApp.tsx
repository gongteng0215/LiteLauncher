import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  ANNOTATION_COLORS,
  type Annotation,
  DEFAULT_TOOL_WIDTHS,
  drawAnnotation,
  hitTestAnnotation,
  type ToolKind,
  translateAnnotation,
} from "./annotations";

interface CaptureMeta {
  x: number;
  y: number;
  width: number;
  height: number;
  mode: string;
}

interface OcrResult {
  text: string;
  language: string;
  lines: string[];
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

export default function OverlayApp() {
  const [meta, setMeta] = useState<CaptureMeta | null>(null);
  const [mode, setMode] = useState<"capture" | "picker">("capture");
  const [sel, setSel] = useState<Rect | null>(null);
  const [isDragging, setIsDragging] = useState(false);
  const [tool, setTool] = useState<ToolKind>("select");
  const [color, setColor] = useState<string>("#ef4444");
  const [toolWidths, setToolWidths] = useState<Record<Exclude<ToolKind, "select">, number>>({
    ...DEFAULT_TOOL_WIDTHS,
  });
  const [annotations, setAnnotations] = useState<Annotation[]>([]);
  const [redoStack, setRedoStack] = useState<Annotation[][]>([]);
  const [selectedAnnId, setSelectedAnnId] = useState<number | null>(null);
  const [draftAnn, setDraftAnn] = useState<Annotation | null>(null);
  const [textEditor, setTextEditor] = useState<{
    x: number;
    y: number;
    value: string;
    editId: number | null;
  } | null>(null);
  const [cursor, setCursor] = useState<{ x: number; y: number; hex: string; rgb: string } | null>(
    null
  );
  const [ocrState, setOcrState] = useState<{
    loading: boolean;
    text: string;
    language: string;
    error: string | null;
  } | null>(null);
  const [banner, setBanner] = useState<string | null>(null);

  const canvasRef = useRef<HTMLCanvasElement>(null);
  const loupeRef = useRef<HTMLCanvasElement>(null);
  const sourceCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const nextIdRef = useRef(1);
  const stepCounterRef = useRef(1);

  const dragRef = useRef<
    | { kind: "new-sel"; startX: number; startY: number }
    | { kind: "move-sel"; startX: number; startY: number; orig: Rect }
    | { kind: "resize-sel"; handle: HandleKind; startX: number; startY: number; orig: Rect }
    | { kind: "draw-ann"; ann: Annotation }
    | { kind: "move-ann"; annId: number; lastX: number; lastY: number }
    | null
  >(null);

  const isZh = navigator.language.toLowerCase().startsWith("zh");

  const resetSession = useCallback(() => {
    setSel(null);
    setTool("select");
    setAnnotations([]);
    setRedoStack([]);
    setSelectedAnnId(null);
    setDraftAnn(null);
    setTextEditor(null);
    setOcrState(null);
    setBanner(null);
    setIsDragging(false);
    stepCounterRef.current = 1;
    dragRef.current = null;
  }, []);

  const loadFrame = useCallback(async () => {
    resetSession();
    try {
      const m = await invoke<CaptureMeta | null>("litesnap_get_frame_meta");
      if (!m) return;
      const bytes = await invoke<ArrayBuffer>("litesnap_get_frame_png");
      if (!bytes || bytes.byteLength === 0) return;

      const blob = new Blob([bytes], { type: "image/png" });
      const url = URL.createObjectURL(blob);
      const img = new Image();
      img.onload = () => {
        const off = document.createElement("canvas");
        off.width = img.naturalWidth;
        off.height = img.naturalHeight;
        const octx = off.getContext("2d", { willReadFrequently: true });
        octx?.drawImage(img, 0, 0);
        sourceCanvasRef.current = off;
        URL.revokeObjectURL(url);
        setMeta(m);
        setMode(m.mode === "picker" ? "picker" : "capture");
      };
      img.src = url;
    } catch (_) {
      // Ignore if frame not ready yet.
    }
  }, [resetSession]);

  useEffect(() => {
    loadFrame();
    const p = listen("litesnap:frame-ready", () => {
      loadFrame();
    });
    return () => {
      p.then((u) => u()).catch(() => {});
    };
  }, [loadFrame]);

  // Convert CSS client coordinates -> physical image pixels.
  const toImgCoords = useCallback(
    (clientX: number, clientY: number) => {
      const canvas = canvasRef.current;
      if (!canvas || !meta) return { x: clientX, y: clientY };
      const rect = canvas.getBoundingClientRect();
      const sx = meta.width / Math.max(1, rect.width);
      const sy = meta.height / Math.max(1, rect.height);
      return {
        x: Math.max(0, Math.min(meta.width, (clientX - rect.left) * sx)),
        y: Math.max(0, Math.min(meta.height, (clientY - rect.top) * sy)),
      };
    },
    [meta]
  );

  // Convert physical image pixels -> CSS client coordinates.
  const toCssCoords = useCallback(
    (ix: number, iy: number) => {
      const canvas = canvasRef.current;
      if (!canvas || !meta) return { x: ix, y: iy };
      const rect = canvas.getBoundingClientRect();
      return {
        x: (ix / meta.width) * rect.width,
        y: (iy / meta.height) * rect.height,
      };
    },
    [meta]
  );

  // Render full frozen frame + scrim + selection + annotations.
  useEffect(() => {
    const canvas = canvasRef.current;
    const src = sourceCanvasRef.current;
    if (!canvas || !src || !meta) return;
    if (canvas.width !== meta.width || canvas.height !== meta.height) {
      canvas.width = meta.width;
      canvas.height = meta.height;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.drawImage(src, 0, 0);

    if (mode === "capture") {
      // Dim everything outside the selection.
      ctx.fillStyle = "rgba(10, 8, 18, 0.45)";
      if (!sel || sel.w < 2 || sel.h < 2) {
        ctx.fillRect(0, 0, canvas.width, canvas.height);
      } else {
        ctx.fillRect(0, 0, canvas.width, sel.y);
        ctx.fillRect(0, sel.y + sel.h, canvas.width, canvas.height - (sel.y + sel.h));
        ctx.fillRect(0, sel.y, sel.x, sel.h);
        ctx.fillRect(sel.x + sel.w, sel.y, canvas.width - (sel.x + sel.w), sel.h);

        // Clip annotations inside the selection.
        ctx.save();
        ctx.beginPath();
        ctx.rect(sel.x, sel.y, sel.w, sel.h);
        ctx.clip();
        for (const ann of annotations) {
          drawAnnotation(ctx, ann, src, ann.id === selectedAnnId);
        }
        if (draftAnn) {
          drawAnnotation(ctx, draftAnn, src, false);
        }
        ctx.restore();

        // Crisp purple selection border.
        ctx.strokeStyle = "#a855f7";
        ctx.lineWidth = Math.max(1.5, window.devicePixelRatio || 1);
        ctx.strokeRect(sel.x + 0.5, sel.y + 0.5, sel.w - 1, sel.h - 1);
      }
    }
  }, [meta, mode, sel, annotations, draftAnn, selectedAnnId]);

  // Render 11x11 pixel magnifier loupe when picking color or before selection.
  useEffect(() => {
    const loupe = loupeRef.current;
    const src = sourceCanvasRef.current;
    if (!loupe || !src || !cursor) return;
    const lctx = loupe.getContext("2d");
    if (!lctx) return;
    const grid = 11;
    const cell = 10;
    loupe.width = grid * cell;
    loupe.height = grid * cell;
    lctx.imageSmoothingEnabled = false;
    lctx.fillStyle = "#111";
    lctx.fillRect(0, 0, loupe.width, loupe.height);
    const half = Math.floor(grid / 2);
    lctx.drawImage(
      src,
      Math.floor(cursor.x) - half,
      Math.floor(cursor.y) - half,
      grid,
      grid,
      0,
      0,
      loupe.width,
      loupe.height
    );
    lctx.strokeStyle = "rgba(255,255,255,0.25)";
    lctx.lineWidth = 1;
    for (let i = 1; i < grid; i++) {
      lctx.beginPath();
      lctx.moveTo(i * cell, 0);
      lctx.lineTo(i * cell, loupe.height);
      lctx.stroke();
      lctx.beginPath();
      lctx.moveTo(0, i * cell);
      lctx.lineTo(loupe.width, i * cell);
      lctx.stroke();
    }
    lctx.strokeStyle = "#a855f7";
    lctx.lineWidth = 2;
    lctx.strokeRect(half * cell, half * cell, cell, cell);
  }, [cursor]);

  const exportCroppedPng = useCallback((): string | null => {
    const src = sourceCanvasRef.current;
    if (!src || !sel || sel.w < 2 || sel.h < 2) return null;
    const out = document.createElement("canvas");
    out.width = sel.w;
    out.height = sel.h;
    const ctx = out.getContext("2d");
    if (!ctx) return null;
    ctx.drawImage(src, sel.x, sel.y, sel.w, sel.h, 0, 0, sel.w, sel.h);
    ctx.save();
    ctx.translate(-sel.x, -sel.y);
    for (const ann of annotations) {
      drawAnnotation(ctx, ann, src, false);
    }
    ctx.restore();
    return out.toDataURL("image/png");
  }, [sel, annotations]);

  const commitTextEditor = useCallback(() => {
    if (!textEditor) return;
    const val = textEditor.value.trim();
    if (textEditor.editId !== null) {
      if (val) {
        setAnnotations((prev) =>
          prev.map((a) => (a.id === textEditor.editId ? { ...a, text: val } : a))
        );
      } else {
        setAnnotations((prev) => prev.filter((a) => a.id !== textEditor.editId));
      }
    } else if (val) {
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
      };
      setAnnotations((prev) => [...prev, next]);
      setRedoStack([]);
    }
    setTextEditor(null);
  }, [textEditor, color, toolWidths.text]);

  const handleClose = useCallback(() => {
    invoke("litesnap_close_overlay").catch(() => {});
  }, []);

  const handleCopy = useCallback(() => {
    commitTextEditor();
    const dataUrl = exportCroppedPng();
    if (!dataUrl) return;
    invoke("litesnap_copy_image", { pngBase64: dataUrl }).catch((e) => setBanner(String(e)));
  }, [commitTextEditor, exportCroppedPng]);

  const handleSave = useCallback(() => {
    commitTextEditor();
    const dataUrl = exportCroppedPng();
    if (!dataUrl) return;
    invoke<string>("litesnap_save_image", { pngBase64: dataUrl }).catch((e) =>
      setBanner(String(e))
    );
  }, [commitTextEditor, exportCroppedPng]);

  const handlePin = useCallback(() => {
    commitTextEditor();
    const dataUrl = exportCroppedPng();
    if (!dataUrl || !meta || !sel) return;
    invoke("litesnap_pin_image", {
      pngBase64: dataUrl,
      screenX: meta.x + sel.x,
      screenY: meta.y + sel.y,
    }).catch((e) => setBanner(String(e)));
  }, [commitTextEditor, exportCroppedPng, meta, sel]);

  const handleOcr = useCallback(() => {
    commitTextEditor();
    const dataUrl = exportCroppedPng();
    if (!dataUrl) return;
    setOcrState({ loading: true, text: "", language: "", error: null });
    invoke<OcrResult>("litesnap_ocr", { pngBase64: dataUrl, language: null })
      .then((res) => {
        setOcrState({ loading: false, text: res.text, language: res.language, error: null });
      })
      .catch((err) => {
        setOcrState({ loading: false, text: "", language: "", error: String(err) });
      });
  }, [commitTextEditor, exportCroppedPng]);

  const handleUndo = useCallback(() => {
    setAnnotations((prev) => {
      if (prev.length === 0) return prev;
      setRedoStack((r) => [...r, prev]);
      return prev.slice(0, -1);
    });
  }, []);

  const handleRedo = useCallback(() => {
    setRedoStack((prev) => {
      if (prev.length === 0) return prev;
      const next = prev[prev.length - 1];
      setAnnotations(next);
      return prev.slice(0, -1);
    });
  }, []);

  // Keyboard shortcuts inside overlay.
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
        if (ocrState) {
          setOcrState(null);
        } else {
          handleClose();
        }
        return;
      }

      // Color picker shortcut C / Shift+C when loupe is active.
      if ((mode === "picker" || !sel) && e.key.toLowerCase() === "c" && cursor) {
        e.preventDefault();
        const val = e.shiftKey ? cursor.rgb : cursor.hex;
        invoke("litesnap_copy_color", { text: val }).catch(() => {});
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
        setAnnotations((prev) => {
          setRedoStack((r) => [...r, prev]);
          return prev.filter((a) => a.id !== selectedAnnId);
        });
        setSelectedAnnId(null);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    textEditor,
    ocrState,
    mode,
    sel,
    cursor,
    selectedAnnId,
    handleClose,
    handleUndo,
    handleRedo,
    handleSave,
    handleCopy,
    handlePin,
  ]);

  const updateCursorSample = (clientX: number, clientY: number) => {
    const src = sourceCanvasRef.current;
    if (!src) return;
    const pt = toImgCoords(clientX, clientY);
    const ix = Math.max(0, Math.min(src.width - 1, Math.floor(pt.x)));
    const iy = Math.max(0, Math.min(src.height - 1, Math.floor(pt.y)));
    const ctx = src.getContext("2d", { willReadFrequently: true });
    if (!ctx) return;
    const d = ctx.getImageData(ix, iy, 1, 1).data;
    setCursor({
      x: ix,
      y: iy,
      hex: rgbToHex(d[0], d[1], d[2]),
      rgb: `rgb(${d[0]}, ${d[1]}, ${d[2]})`,
    });
  };

  const onCanvasMouseDown = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (e.button === 2) {
      e.preventDefault();
      if (sel) {
        resetSession();
      } else {
        handleClose();
      }
      return;
    }
    if (e.button !== 0) return;

    if (textEditor) {
      commitTextEditor();
      return;
    }

    const pt = toImgCoords(e.clientX, e.clientY);

    if (mode === "picker") {
      if (cursor) {
        invoke("litesnap_copy_color", { text: e.shiftKey ? cursor.rgb : cursor.hex }).catch(
          () => {}
        );
      }
      return;
    }

    if (!sel) {
      dragRef.current = { kind: "new-sel", startX: pt.x, startY: pt.y };
      setIsDragging(true);
      setSel({ x: Math.round(pt.x), y: Math.round(pt.y), w: 0, h: 0 });
      return;
    }

    const insideSel =
      pt.x >= sel.x && pt.x <= sel.x + sel.w && pt.y >= sel.y && pt.y <= sel.y + sel.h;

    if (!insideSel) {
      return;
    }

    if (tool === "select") {
      const hit = hitTestAnnotation(annotations, pt.x, pt.y);
      if (hit) {
        setSelectedAnnId(hit.id);
        dragRef.current = { kind: "move-ann", annId: hit.id, lastX: pt.x, lastY: pt.y };
        setIsDragging(true);
        return;
      }
      setSelectedAnnId(null);
      dragRef.current = { kind: "move-sel", startX: pt.x, startY: pt.y, orig: { ...sel } };
      setIsDragging(true);
      return;
    }

    if (tool === "step") {
      const ann: Annotation = {
        id: nextIdRef.current++,
        tool: "step",
        color,
        width: toolWidths.step,
        x1: pt.x,
        y1: pt.y,
        x2: pt.x,
        y2: pt.y,
        stepNum: stepCounterRef.current++,
      };
      setAnnotations((prev) => [...prev, ann]);
      setRedoStack([]);
      return;
    }

    if (tool === "text") {
      const hit = hitTestAnnotation(annotations, pt.x, pt.y);
      if (hit && hit.tool === "text") {
        setTextEditor({ x: hit.x1, y: hit.y1, value: hit.text ?? "", editId: hit.id });
      } else {
        setTextEditor({ x: pt.x, y: pt.y, value: "", editId: null });
      }
      return;
    }

    const newAnn: Annotation = {
      id: nextIdRef.current++,
      tool,
      color,
      width: toolWidths[tool],
      x1: pt.x,
      y1: pt.y,
      x2: pt.x,
      y2: pt.y,
      points:
        tool === "pen" || tool === "highlight" || tool === "mosaic"
          ? [{ x: pt.x, y: pt.y }]
          : undefined,
    };
    setDraftAnn(newAnn);
    dragRef.current = { kind: "draw-ann", ann: newAnn };
    setIsDragging(true);
  };

  const onMouseMove = (e: React.MouseEvent) => {
    if (mode === "picker" || !sel) {
      updateCursorSample(e.clientX, e.clientY);
    }

    const d = dragRef.current;
    if (!d || !meta) return;
    const pt = toImgCoords(e.clientX, e.clientY);

    if (d.kind === "new-sel") {
      setSel(normalizeRect(d.startX, d.startY, pt.x, pt.y));
    } else if (d.kind === "move-sel") {
      const dx = Math.round(pt.x - d.startX);
      const dy = Math.round(pt.y - d.startY);
      const nx = Math.max(0, Math.min(meta.width - d.orig.w, d.orig.x + dx));
      const ny = Math.max(0, Math.min(meta.height - d.orig.h, d.orig.y + dy));
      setSel({ x: nx, y: ny, w: d.orig.w, h: d.orig.h });
    } else if (d.kind === "resize-sel") {
      let x1 = d.orig.x;
      let y1 = d.orig.y;
      let x2 = d.orig.x + d.orig.w;
      let y2 = d.orig.y + d.orig.h;
      if (d.handle.includes("w")) x1 = pt.x;
      if (d.handle.includes("e")) x2 = pt.x;
      if (d.handle.includes("n")) y1 = pt.y;
      if (d.handle.includes("s")) y2 = pt.y;
      setSel(normalizeRect(x1, y1, x2, y2));
    } else if (d.kind === "draw-ann") {
      const updated: Annotation = d.ann.points
        ? { ...d.ann, x2: pt.x, y2: pt.y, points: [...d.ann.points, { x: pt.x, y: pt.y }] }
        : { ...d.ann, x2: pt.x, y2: pt.y };
      d.ann = updated;
      setDraftAnn(updated);
    } else if (d.kind === "move-ann") {
      const dx = pt.x - d.lastX;
      const dy = pt.y - d.lastY;
      d.lastX = pt.x;
      d.lastY = pt.y;
      setAnnotations((prev) =>
        prev.map((a) => (a.id === d.annId ? translateAnnotation(a, dx, dy) : a))
      );
    }
  };

  const finishDrag = useCallback(() => {
    const d = dragRef.current;
    dragRef.current = null;
    setIsDragging(false);
    if (!d) return;
    if (d.kind === "new-sel") {
      setSel((cur) => (cur && cur.w >= 6 && cur.h >= 6 ? { ...cur } : null));
    } else if (d.kind === "draw-ann") {
      setAnnotations((prev) => [...prev, d.ann]);
      setRedoStack([]);
      setDraftAnn(null);
    }
  }, []);

  useEffect(() => {
    window.addEventListener("mouseup", finishDrag);
    return () => window.removeEventListener("mouseup", finishDrag);
  }, [finishDrag]);

  const activeStrokeWidth =
    tool === "select" ? 3 : toolWidths[tool];

  const setActiveStrokeWidth = (val: number) => {
    if (tool === "select") return;
    setToolWidths((prev) => ({ ...prev, [tool]: val }));
  };

  // Compute CSS positions for handles & floating toolbar.
  const selCss =
    sel && sel.w >= 6 && sel.h >= 6
      ? (() => {
          const tl = toCssCoords(sel.x, sel.y);
          const br = toCssCoords(sel.x + sel.w, sel.y + sel.h);
          return { x: tl.x, y: tl.y, w: br.x - tl.x, h: br.y - tl.y };
        })()
      : null;

  const toolbarPos = (() => {
    if (!selCss) return null;
    const tbW = Math.min(680, window.innerWidth - 16);
    const tbH = tool === "select" ? 46 : 86;
    const left = Math.max(8, Math.min(window.innerWidth - tbW - 8, selCss.x + selCss.w - tbW));
    let top = selCss.y + selCss.h + 10;
    if (top + tbH > window.innerHeight - 8) {
      top = selCss.y - tbH - 10;
    }
    if (top < 8) {
      top = Math.max(8, Math.min(window.innerHeight - tbH - 8, selCss.y + selCss.h - tbH - 10));
    }
    return { left, top };
  })();

  const handles: { kind: HandleKind; style: React.CSSProperties; cursor: string }[] = selCss
    ? [
        { kind: "nw", style: { left: selCss.x - 4, top: selCss.y - 4 }, cursor: "nwse-resize" },
        { kind: "n", style: { left: selCss.x + selCss.w / 2 - 4, top: selCss.y - 4 }, cursor: "ns-resize" },
        { kind: "ne", style: { left: selCss.x + selCss.w - 4, top: selCss.y - 4 }, cursor: "nesw-resize" },
        { kind: "e", style: { left: selCss.x + selCss.w - 4, top: selCss.y + selCss.h / 2 - 4 }, cursor: "ew-resize" },
        { kind: "se", style: { left: selCss.x + selCss.w - 4, top: selCss.y + selCss.h - 4 }, cursor: "nwse-resize" },
        { kind: "s", style: { left: selCss.x + selCss.w / 2 - 4, top: selCss.y + selCss.h - 4 }, cursor: "ns-resize" },
        { kind: "sw", style: { left: selCss.x - 4, top: selCss.y + selCss.h - 4 }, cursor: "nesw-resize" },
        { kind: "w", style: { left: selCss.x - 4, top: selCss.y + selCss.h / 2 - 4 }, cursor: "ew-resize" },
      ]
    : [];

  const tools: { id: ToolKind; label: string; zh: string }[] = [
    { id: "select", label: "Move", zh: "移动" },
    { id: "rect", label: "Rect", zh: "矩形" },
    { id: "ellipse", label: "Oval", zh: "椭圆" },
    { id: "arrow", label: "Arrow", zh: "箭头" },
    { id: "pen", label: "Pen", zh: "画笔" },
    { id: "mosaic", label: "Mosaic", zh: "马赛克" },
    { id: "highlight", label: "Mark", zh: "高亮" },
    { id: "step", label: "1-2-3", zh: "序号" },
    { id: "text", label: "Text", zh: "文字" },
  ];

  const showLoupe = (mode === "picker" || !sel) && cursor !== null;
  const loupePos = cursor
    ? (() => {
        const c = toCssCoords(cursor.x, cursor.y);
        const w = 136;
        const h = 166;
        const left = c.x + 20 + w > window.innerWidth ? c.x - w - 16 : c.x + 20;
        const top = c.y + 20 + h > window.innerHeight ? c.y - h - 16 : c.y + 20;
        return { left, top };
      })()
    : null;

  return (
    <div
      className="fixed inset-0 overflow-hidden select-none bg-black"
      onMouseMove={onMouseMove}
      onMouseUp={finishDrag}
      onContextMenu={(e) => e.preventDefault()}
    >
      <canvas
        ref={canvasRef}
        onMouseDown={onCanvasMouseDown}
        onDoubleClick={() => {
          if (mode === "capture" && sel && tool === "select") handleCopy();
        }}
        className="h-full w-full block"
        style={{
          cursor:
            mode === "picker" || !sel
              ? "crosshair"
              : tool === "select"
                ? "move"
                : tool === "text"
                  ? "text"
                  : "crosshair",
        }}
      />

      {/* Selection size pill */}
      {selCss && sel && (
        <div
          className="pointer-events-none fixed z-20 rounded bg-[#14101f]/90 px-2 py-0.5 font-mono text-[11px] text-white border border-purple-400/40"
          style={{
            left: Math.max(6, selCss.x),
            top: Math.max(6, selCss.y - 26),
          }}
        >
          {sel.w} × {sel.h}
        </div>
      )}

      {/* 8 resize handles */}
      {sel &&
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
              setIsDragging(true);
            }}
            className="fixed z-20 h-2.5 w-2.5 rounded-xs border border-purple-500 bg-white"
            style={{ ...h.style, cursor: h.cursor }}
          />
        ))}

      {/* Color picker loupe */}
      {showLoupe && loupePos && cursor && (
        <div
          className="pointer-events-none fixed z-30 w-[136px] overflow-hidden rounded-lg border border-purple-400/60 bg-[#14101f]/95 shadow-2xl text-white"
          style={{ left: loupePos.left, top: loupePos.top }}
        >
          <canvas ref={loupeRef} className="block w-full h-[110px]" />
          <div className="px-2 py-1.5 text-[11px] space-y-0.5">
            <div className="flex items-center gap-1.5 font-mono font-semibold">
              <span
                className="h-3 w-3 rounded-xs border border-white/40 shrink-0"
                style={{ backgroundColor: cursor.hex }}
              />
              <span>{cursor.hex}</span>
            </div>
            <div className="text-[10px] text-white/70 truncate">
              {mode === "picker"
                ? isZh
                  ? "左键/C 复制HEX · Esc取消"
                  : "Click/C copy HEX · Esc"
                : isZh
                  ? "拖拽框选 · C 复制色值"
                  : "Drag select · C copy"}
            </div>
          </div>
        </div>
      )}

      {/* Inline text annotation editor */}
      {textEditor && (() => {
        const pos = toCssCoords(textEditor.x, textEditor.y);
        return (
          <textarea
            autoFocus
            value={textEditor.value}
            onChange={(e) => setTextEditor({ ...textEditor, value: e.target.value })}
            onBlur={commitTextEditor}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                commitTextEditor();
              } else if (e.key === "Escape") {
                e.preventDefault();
                setTextEditor(null);
              }
            }}
            rows={1}
            placeholder={isZh ? "输入文字..." : "Type text..."}
            className="fixed z-30 min-w-[120px] rounded border border-purple-400 bg-black/65 px-2 py-1 text-sm font-semibold focus:outline-none"
            style={{ left: pos.x, top: pos.y, color }}
          />
        );
      })()}

      {/* Floating toolbar */}
      {toolbarPos && !isDragging && (
        <div
          onMouseDown={(e) => e.stopPropagation()}
          className="fixed z-30 flex max-w-[calc(100vw-16px)] flex-col gap-1.5 rounded-xl border border-white/15 bg-[#151120]/95 p-2 text-xs text-white shadow-2xl backdrop-blur"
          style={{ left: toolbarPos.left, top: toolbarPos.top }}
        >
          {/* Row 1: 8 tools + undo/redo + actions */}
          <div className="flex items-center gap-1 flex-wrap">
            {tools.map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => setTool(item.id)}
                className={`rounded-md px-2 py-1 text-[11px] cursor-pointer transition-colors ${
                  tool === item.id
                    ? "bg-purple-600 text-white font-medium"
                    : "text-white/80 hover:bg-white/10"
                }`}
              >
                {isZh ? item.zh : item.label}
              </button>
            ))}

            <span className="mx-1 h-4 w-px bg-white/15" />

            <button
              type="button"
              onClick={handleUndo}
              disabled={annotations.length === 0}
              className="rounded-md px-1.5 py-1 text-[11px] text-white/80 hover:bg-white/10 disabled:opacity-35 cursor-pointer"
            >
              {isZh ? "撤销" : "Undo"}
            </button>
            <button
              type="button"
              onClick={handleRedo}
              disabled={redoStack.length === 0}
              className="rounded-md px-1.5 py-1 text-[11px] text-white/80 hover:bg-white/10 disabled:opacity-35 cursor-pointer"
            >
              {isZh ? "重做" : "Redo"}
            </button>

            <span className="mx-1 h-4 w-px bg-white/15" />

            <button
              type="button"
              onClick={handleOcr}
              className="rounded-md bg-white/10 px-2 py-1 text-[11px] font-medium hover:bg-white/20 cursor-pointer"
            >
              OCR
            </button>
            <button
              type="button"
              onClick={handlePin}
              className="rounded-md bg-white/10 px-2 py-1 text-[11px] font-medium hover:bg-white/20 cursor-pointer"
            >
              {isZh ? "贴图 F3" : "Pin F3"}
            </button>
            <button
              type="button"
              onClick={handleSave}
              className="rounded-md bg-white/10 px-2 py-1 text-[11px] font-medium hover:bg-white/20 cursor-pointer"
            >
              {isZh ? "保存" : "Save"}
            </button>
            <button
              type="button"
              onClick={handleCopy}
              className="rounded-md bg-purple-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-purple-500 cursor-pointer"
            >
              {isZh ? "复制 ↵" : "Copy ↵"}
            </button>
            <button
              type="button"
              onClick={handleClose}
              className="rounded-md px-1.5 py-1 text-[11px] text-white/65 hover:bg-white/10 hover:text-white cursor-pointer"
            >
              ✕
            </button>
          </div>

          {/* Row 2: Color swatches + per-tool stroke width */}
          {tool !== "select" && (
            <div className="flex items-center justify-between gap-3 border-t border-white/10 pt-1.5">
              <div className="flex items-center gap-1.5">
                {ANNOTATION_COLORS.map((hex) => (
                  <button
                    key={hex}
                    type="button"
                    onClick={() => setColor(hex)}
                    style={{ backgroundColor: hex }}
                    className={`h-4 w-4 rounded-full cursor-pointer ${
                      color === hex ? "ring-2 ring-white ring-offset-1 ring-offset-[#151120]" : ""
                    }`}
                  />
                ))}
              </div>
              <label className="flex items-center gap-2 text-[11px] text-white/75">
                <span>{isZh ? "粗细" : "Size"}</span>
                <input
                  type="range"
                  min={1}
                  max={24}
                  value={activeStrokeWidth}
                  onChange={(e) => setActiveStrokeWidth(Number(e.target.value))}
                  className="w-24 accent-purple-500"
                />
                <span className="w-6 font-mono text-right">{activeStrokeWidth}</span>
              </label>
            </div>
          )}
        </div>
      )}

      {/* OCR result popup card */}
      {ocrState && (
        <div
          onMouseDown={(e) => e.stopPropagation()}
          className="fixed right-6 top-6 z-40 w-96 max-w-[90vw] rounded-xl border border-purple-400/50 bg-[#151120]/95 p-4 text-xs text-white shadow-2xl space-y-2.5"
        >
          <div className="flex items-center justify-between">
            <div className="font-semibold">
              {isZh ? "WinRT OCR 识别结果" : "WinRT OCR Result"}
              {ocrState.language && (
                <span className="ml-2 rounded bg-white/10 px-1.5 py-0.5 font-mono text-[10px] text-purple-200">
                  {ocrState.language}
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
              {isZh ? "正在识别文字..." : "Recognizing text..."}
            </div>
          ) : ocrState.error ? (
            <div className="rounded bg-red-500/20 p-2.5 text-red-200">{ocrState.error}</div>
          ) : (
            <>
              <textarea
                readOnly
                value={ocrState.text || (isZh ? "未识别到文字" : "No text detected")}
                rows={6}
                className="w-full rounded-lg border border-white/15 bg-black/40 p-2.5 text-xs text-white focus:outline-none select-text"
              />
              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => {
                    invoke("litesnap_copy_color", { text: ocrState.text }).catch(() => {});
                  }}
                  disabled={!ocrState.text}
                  className="rounded-md bg-purple-600 px-3 py-1.5 font-medium text-white hover:bg-purple-500 disabled:opacity-40 cursor-pointer"
                >
                  {isZh ? "复制文字并关闭" : "Copy & Close"}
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
