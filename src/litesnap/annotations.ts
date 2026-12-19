export type ToolKind =
  | "select"
  | "rect"
  | "ellipse"
  | "arrow"
  | "pen"
  | "mosaic"
  | "highlight"
  | "step"
  | "text";

export interface Point {
  x: number;
  y: number;
}

export interface Annotation {
  id: number;
  tool: Exclude<ToolKind, "select">;
  color: string;
  width: number;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  points?: Point[];
  text?: string;
  stepNum?: number;
}

export const DEFAULT_TOOL_WIDTHS: Record<Exclude<ToolKind, "select">, number> = {
  rect: 3,
  ellipse: 3,
  arrow: 4,
  pen: 3,
  mosaic: 14,
  highlight: 16,
  step: 4,
  text: 4,
};

export const ANNOTATION_COLORS = [
  "#ef4444",
  "#9333ea",
  "#f59e0b",
  "#10b981",
  "#3b82f6",
  "#ffffff",
  "#111827",
];

export function drawAnnotation(
  ctx: CanvasRenderingContext2D,
  ann: Annotation,
  sourceCanvas: HTMLCanvasElement | null,
  selected = false
) {
  ctx.save();
  ctx.strokeStyle = ann.color;
  ctx.fillStyle = ann.color;
  ctx.lineWidth = ann.width;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  switch (ann.tool) {
    case "rect": {
      const x = Math.min(ann.x1, ann.x2);
      const y = Math.min(ann.y1, ann.y2);
      const w = Math.abs(ann.x2 - ann.x1);
      const h = Math.abs(ann.y2 - ann.y1);
      ctx.strokeRect(x, y, w, h);
      break;
    }
    case "ellipse": {
      const cx = (ann.x1 + ann.x2) / 2;
      const cy = (ann.y1 + ann.y2) / 2;
      const rx = Math.abs(ann.x2 - ann.x1) / 2;
      const ry = Math.abs(ann.y2 - ann.y1) / 2;
      if (rx > 0.5 && ry > 0.5) {
        ctx.beginPath();
        ctx.ellipse(cx, cy, rx, ry, 0, 0, Math.PI * 2);
        ctx.stroke();
      }
      break;
    }
    case "arrow": {
      const dx = ann.x2 - ann.x1;
      const dy = ann.y2 - ann.y1;
      const len = Math.hypot(dx, dy);
      if (len > 2) {
        const angle = Math.atan2(dy, dx);
        const headLen = Math.max(12, ann.width * 3.8);
        const headHalf = Math.PI / 7;
        const shaftEndX = ann.x2 - Math.cos(angle) * headLen * 0.72;
        const shaftEndY = ann.y2 - Math.sin(angle) * headLen * 0.72;
        ctx.beginPath();
        ctx.moveTo(ann.x1, ann.y1);
        ctx.lineTo(shaftEndX, shaftEndY);
        ctx.stroke();

        ctx.beginPath();
        ctx.moveTo(ann.x2, ann.y2);
        ctx.lineTo(
          ann.x2 - headLen * Math.cos(angle - headHalf),
          ann.y2 - headLen * Math.sin(angle - headHalf)
        );
        ctx.lineTo(
          ann.x2 - headLen * Math.cos(angle + headHalf),
          ann.y2 - headLen * Math.sin(angle + headHalf)
        );
        ctx.closePath();
        ctx.fill();
      }
      break;
    }
    case "pen": {
      const pts = ann.points ?? [];
      if (pts.length > 1) {
        ctx.beginPath();
        ctx.moveTo(pts[0].x, pts[0].y);
        for (let i = 1; i < pts.length; i++) {
          ctx.lineTo(pts[i].x, pts[i].y);
        }
        ctx.stroke();
      }
      break;
    }
    case "highlight": {
      const pts = ann.points ?? [];
      if (pts.length > 1) {
        ctx.globalAlpha = 0.36;
        ctx.lineWidth = Math.max(10, ann.width);
        ctx.beginPath();
        ctx.moveTo(pts[0].x, pts[0].y);
        for (let i = 1; i < pts.length; i++) {
          ctx.lineTo(pts[i].x, pts[i].y);
        }
        ctx.stroke();
      }
      break;
    }
    case "mosaic": {
      const pts = ann.points ?? [];
      if (sourceCanvas && pts.length > 0) {
        const sctx = sourceCanvas.getContext("2d", { willReadFrequently: true });
        if (sctx) {
          const block = Math.max(8, Math.round(ann.width * 0.85));
          const radius = Math.max(block, Math.round(ann.width * 1.1));
          const painted = new Set<string>();
          for (const p of pts) {
            const minBx = Math.floor((p.x - radius) / block);
            const maxBx = Math.floor((p.x + radius) / block);
            const minBy = Math.floor((p.y - radius) / block);
            const maxBy = Math.floor((p.y + radius) / block);
            for (let by = minBy; by <= maxBy; by++) {
              for (let bx = minBx; bx <= maxBx; bx++) {
                const key = `${bx},${by}`;
                if (painted.has(key)) continue;
                painted.add(key);
                const sx = Math.max(0, Math.min(sourceCanvas.width - 1, bx * block + Math.floor(block / 2)));
                const sy = Math.max(0, Math.min(sourceCanvas.height - 1, by * block + Math.floor(block / 2)));
                const px = sctx.getImageData(sx, sy, 1, 1).data;
                ctx.fillStyle = `rgb(${px[0]},${px[1]},${px[2]})`;
                ctx.fillRect(bx * block, by * block, block, block);
              }
            }
          }
        }
      }
      break;
    }
    case "step": {
      const r = Math.max(12, ann.width * 3.4);
      ctx.beginPath();
      ctx.arc(ann.x1, ann.y1, r, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 2;
      ctx.stroke();
      ctx.fillStyle = "#ffffff";
      ctx.font = `700 ${Math.round(r * 1.15)}px "Segoe UI", sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(String(ann.stepNum ?? 1), ann.x1, ann.y1 + 1);
      break;
    }
    case "text": {
      const txt = ann.text ?? "";
      if (txt) {
        const fontSize = Math.max(14, ann.width * 4.5);
        ctx.font = `600 ${fontSize}px "Segoe UI", "Microsoft YaHei UI", sans-serif`;
        ctx.textBaseline = "top";
        ctx.shadowColor = "rgba(0,0,0,0.45)";
        ctx.shadowBlur = 4;
        const lines = txt.split("\n");
        lines.forEach((line, idx) => {
          ctx.fillText(line, ann.x1, ann.y1 + idx * fontSize * 1.25);
        });
      }
      break;
    }
  }

  if (selected) {
    const b = annotationBounds(ann);
    ctx.setLineDash([4, 3]);
    ctx.strokeStyle = "#a855f7";
    ctx.lineWidth = 1.5;
    ctx.strokeRect(b.x - 4, b.y - 4, b.w + 8, b.h + 8);
  }
  ctx.restore();
}

export function annotationBounds(ann: Annotation): { x: number; y: number; w: number; h: number } {
  if (ann.points && ann.points.length > 0) {
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    for (const p of ann.points) {
      if (p.x < minX) minX = p.x;
      if (p.y < minY) minY = p.y;
      if (p.x > maxX) maxX = p.x;
      if (p.y > maxY) maxY = p.y;
    }
    return { x: minX, y: minY, w: Math.max(12, maxX - minX), h: Math.max(12, maxY - minY) };
  }
  if (ann.tool === "step") {
    const r = Math.max(12, ann.width * 3.4);
    return { x: ann.x1 - r, y: ann.y1 - r, w: r * 2, h: r * 2 };
  }
  if (ann.tool === "text") {
    const fontSize = Math.max(14, ann.width * 4.5);
    const lines = (ann.text ?? "").split("\n");
    const maxChars = Math.max(2, ...lines.map((l) => l.length));
    return { x: ann.x1, y: ann.y1, w: maxChars * fontSize * 0.72, h: lines.length * fontSize * 1.25 };
  }
  const x = Math.min(ann.x1, ann.x2);
  const y = Math.min(ann.y1, ann.y2);
  return { x, y, w: Math.max(10, Math.abs(ann.x2 - ann.x1)), h: Math.max(10, Math.abs(ann.y2 - ann.y1)) };
}

export function hitTestAnnotation(anns: Annotation[], px: number, py: number): Annotation | null {
  for (let i = anns.length - 1; i >= 0; i--) {
    const b = annotationBounds(anns[i]);
    if (px >= b.x - 8 && px <= b.x + b.w + 8 && py >= b.y - 8 && py <= b.y + b.h + 8) {
      return anns[i];
    }
  }
  return null;
}

export function translateAnnotation(ann: Annotation, dx: number, dy: number): Annotation {
  return {
    ...ann,
    x1: ann.x1 + dx,
    y1: ann.y1 + dy,
    x2: ann.x2 + dx,
    y2: ann.y2 + dy,
    points: ann.points?.map((p) => ({ x: p.x + dx, y: p.y + dy })),
  };
}
