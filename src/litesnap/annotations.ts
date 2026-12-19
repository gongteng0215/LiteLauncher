export type ToolKind =
  | "select"
  | "rect"
  | "ellipse"
  | "line"
  | "arrow"
  | "pen"
  | "highlight"
  | "text"
  | "step"
  | "mosaic"
  | "blur"
  | "eraser";

export type DrawToolKind = Exclude<ToolKind, "select">;

export interface Point {
  x: number;
  y: number;
}

export interface Annotation {
  id: number;
  tool: Exclude<DrawToolKind, "eraser">;
  color: string;
  width: number;
  filled?: boolean;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  points?: Point[];
  text?: string;
  maxWidth?: number;
  stepNum?: number;
}

export const DEFAULT_TOOL_WIDTHS: Record<DrawToolKind, number> = {
  rect: 3,
  ellipse: 3,
  line: 3,
  arrow: 4,
  pen: 4,
  highlight: 18,
  text: 5,
  step: 4,
  mosaic: 16,
  blur: 18,
  eraser: 18,
};

export const ANNOTATION_COLORS = [
  "#ff3b30",
  "#ff9500",
  "#ffcc00",
  "#34c759",
  "#0ea5e9",
  "#9d63ff",
  "#ffffff",
  "#111827",
];

export function toolBrushRadiusImg(tool: DrawToolKind, width: number): number {
  switch (tool) {
    case "pen":
      return Math.max(2, width / 2);
    case "highlight":
      return Math.max(6, Math.max(10, width) / 2);
    case "mosaic":
    case "blur":
      return Math.max(12, width * 1.35);
    case "eraser":
      return Math.max(10, width * 1.2);
    case "step":
      return Math.max(12, width * 3.4);
    default:
      return Math.max(2, width / 2);
  }
}

export function wrapTextLines(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth?: number
): string[] {
  const limit = maxWidth && maxWidth > 20 ? maxWidth : Infinity;
  const out: string[] = [];
  for (const para of text.split("\n")) {
    if (!para) {
      out.push("");
      continue;
    }
    if (!Number.isFinite(limit) || ctx.measureText(para).width <= limit) {
      out.push(para);
      continue;
    }
    let current = "";
    for (const ch of Array.from(para)) {
      const candidate = current + ch;
      if (current && ctx.measureText(candidate).width > limit) {
        // Prefer breaking at the last ASCII space if one exists in the current line.
        const lastSpace = current.lastIndexOf(" ");
        if (lastSpace > 0 && ch !== " ") {
          out.push(current.slice(0, lastSpace));
          current = current.slice(lastSpace + 1) + ch;
        } else {
          out.push(current);
          current = ch === " " ? "" : ch;
        }
      } else {
        current = candidate;
      }
    }
    if (current || out.length === 0) {
      out.push(current);
    }
  }
  return out;
}

export function drawAnnotation(
  ctx: CanvasRenderingContext2D,
  ann: Annotation,
  sourceCanvas: HTMLCanvasElement | null,
  sourcePixels: ImageData | null,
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
      if (ann.filled) ctx.fillRect(x, y, w, h);
      else ctx.strokeRect(x, y, w, h);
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
        if (ann.filled) ctx.fill();
        else ctx.stroke();
      }
      break;
    }
    case "line": {
      ctx.beginPath();
      ctx.moveTo(ann.x1, ann.y1);
      ctx.lineTo(ann.x2, ann.y2);
      ctx.stroke();
      break;
    }
    case "arrow": {
      const dx = ann.x2 - ann.x1;
      const dy = ann.y2 - ann.y1;
      const shaftLen = Math.hypot(dx, dy);
      if (shaftLen >= 1) {
        const angle = Math.atan2(dy, dx);
        const cos = Math.cos(angle);
        const sin = Math.sin(angle);
        const px = -sin;
        const py = cos;
        const size = Math.max(2, ann.width);

        let headLength = Math.min(size * 3.4, shaftLen * 0.42);
        let headHalf = size * 2.35;
        let neckHalf = size * 0.78;
        if (shaftLen < headLength + size * 1.5) {
          headLength = Math.max(shaftLen * 0.5, size * 2);
          headHalf = size * 2.1;
          neckHalf = size * 0.7;
        }

        const baseX = ann.x2 - cos * headLength;
        const baseY = ann.y2 - sin * headLength;

        ctx.beginPath();
        ctx.moveTo(ann.x2, ann.y2);
        ctx.lineTo(baseX + px * headHalf, baseY + py * headHalf);
        ctx.lineTo(baseX + px * neckHalf, baseY + py * neckHalf);
        ctx.lineTo(ann.x1, ann.y1);
        ctx.lineTo(baseX - px * neckHalf, baseY - py * neckHalf);
        ctx.lineTo(baseX - px * headHalf, baseY - py * headHalf);
        ctx.closePath();
        ctx.fill();
      }
      break;
    }
    case "pen": {
      const pts = ann.points ?? [];
      if (pts.length === 1) {
        ctx.beginPath();
        ctx.arc(pts[0].x, pts[0].y, Math.max(1.5, ann.width / 2), 0, Math.PI * 2);
        ctx.fill();
      } else if (pts.length > 1) {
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
      const lw = Math.max(10, ann.width);
      ctx.globalAlpha = 0.38;
      ctx.lineWidth = lw;
      if (pts.length === 1) {
        ctx.beginPath();
        ctx.arc(pts[0].x, pts[0].y, lw / 2, 0, Math.PI * 2);
        ctx.fill();
      } else if (pts.length > 1) {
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
      if (sourcePixels && pts.length > 0) {
        const sw = sourcePixels.width;
        const sh = sourcePixels.height;
        const data = sourcePixels.data;
        const block = Math.max(8, Math.round(ann.width * 0.7));
        const radius = toolBrushRadiusImg("mosaic", ann.width);
        const rSq = radius * radius;
        const painted = new Set<number>();

        for (const p of pts) {
          const minBx = Math.max(0, Math.floor((p.x - radius) / block));
          const maxBx = Math.min(Math.floor((sw - 1) / block), Math.floor((p.x + radius) / block));
          const minBy = Math.max(0, Math.floor((p.y - radius) / block));
          const maxBy = Math.min(Math.floor((sh - 1) / block), Math.floor((p.y + radius) / block));
          for (let by = minBy; by <= maxBy; by++) {
            const cy = by * block + block * 0.5;
            for (let bx = minBx; bx <= maxBx; bx++) {
              const cx = bx * block + block * 0.5;
              const dx = cx - p.x;
              const dy = cy - p.y;
              if (dx * dx + dy * dy > rSq) continue;
              const key = by * 100000 + bx;
              if (painted.has(key)) continue;
              painted.add(key);

              // Average a 3x3 grid of samples inside the tile from cached RAM ImageData.
              const x0 = bx * block;
              const y0 = by * block;
              const x1 = Math.min(sw, x0 + block);
              const y1 = Math.min(sh, y0 + block);
              const step = Math.max(1, Math.floor(block / 3));
              let rSum = 0;
              let gSum = 0;
              let bSum = 0;
              let count = 0;
              for (let sy = y0; sy < y1; sy += step) {
                const rowOff = sy * sw;
                for (let sx = x0; sx < x1; sx += step) {
                  const idx = (rowOff + sx) * 4;
                  rSum += data[idx];
                  gSum += data[idx + 1];
                  bSum += data[idx + 2];
                  count++;
                }
              }
              if (count > 0) {
                ctx.fillStyle = `rgb(${Math.round(rSum / count)},${Math.round(gSum / count)},${Math.round(bSum / count)})`;
                ctx.fillRect(x0, y0, x1 - x0, y1 - y0);
              }
            }
          }
        }
      }
      break;
    }
    case "blur": {
      const pts = ann.points ?? [];
      if (sourceCanvas && pts.length > 0) {
        const radius = toolBrushRadiusImg("blur", ann.width);
        let minX = Infinity;
        let minY = Infinity;
        let maxX = -Infinity;
        let maxY = -Infinity;
        for (const p of pts) {
          if (p.x < minX) minX = p.x;
          if (p.y < minY) minY = p.y;
          if (p.x > maxX) maxX = p.x;
          if (p.y > maxY) maxY = p.y;
        }
        const pad = Math.ceil(radius + 8);
        const rx = Math.max(0, Math.floor(minX - pad));
        const ry = Math.max(0, Math.floor(minY - pad));
        const rw = Math.min(sourceCanvas.width - rx, Math.ceil(maxX - minX + pad * 2));
        const rh = Math.min(sourceCanvas.height - ry, Math.ceil(maxY - minY + pad * 2));
        if (rw > 2 && rh > 2) {
          // Reliable, driver-independent smooth downscale->upscale blur.
          const factor = Math.max(6, Math.min(18, Math.round(ann.width * 0.65)));
          const smallW = Math.max(2, Math.round(rw / factor));
          const smallH = Math.max(2, Math.round(rh / factor));
          const tmp = document.createElement("canvas");
          tmp.width = smallW;
          tmp.height = smallH;
          const tctx = tmp.getContext("2d");
          if (tctx) {
            tctx.imageSmoothingEnabled = true;
            tctx.imageSmoothingQuality = "high";
            tctx.drawImage(sourceCanvas, rx, ry, rw, rh, 0, 0, smallW, smallH);

            ctx.save();
            ctx.beginPath();
            for (const p of pts) {
              ctx.moveTo(p.x + radius, p.y);
              ctx.arc(p.x, p.y, radius, 0, Math.PI * 2);
            }
            ctx.clip();
            ctx.imageSmoothingEnabled = true;
            ctx.imageSmoothingQuality = "high";
            ctx.drawImage(tmp, 0, 0, smallW, smallH, rx, ry, rw, rh);
            ctx.restore();
          }
        }
      }
      break;
    }
    case "step": {
      const r = toolBrushRadiusImg("step", ann.width);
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
        const lines = wrapTextLines(ctx, txt, ann.maxWidth);
        lines.forEach((line, idx) => {
          ctx.fillText(line, ann.x1, ann.y1 + idx * fontSize * 1.28);
        });
      }
      break;
    }
  }

  if (selected) {
    const b = annotationBounds(ann);
    ctx.setLineDash([4, 3]);
    ctx.strokeStyle = "#7dd3fc";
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
    const pad = ann.tool === "mosaic" || ann.tool === "blur" ? toolBrushRadiusImg(ann.tool, ann.width) : ann.width / 2;
    return {
      x: minX - pad,
      y: minY - pad,
      w: Math.max(12, maxX - minX + pad * 2),
      h: Math.max(12, maxY - minY + pad * 2),
    };
  }
  if (ann.tool === "step") {
    const r = toolBrushRadiusImg("step", ann.width);
    return { x: ann.x1 - r, y: ann.y1 - r, w: r * 2, h: r * 2 };
  }
  if (ann.tool === "text") {
    const fontSize = Math.max(14, ann.width * 4.5);
    const txt = ann.text ?? "";
    const measureCanvas =
      typeof document !== "undefined" ? document.createElement("canvas") : null;
    const mctx = measureCanvas?.getContext("2d");
    if (mctx) {
      mctx.font = `600 ${fontSize}px "Segoe UI", "Microsoft YaHei UI", sans-serif`;
      const lines = wrapTextLines(mctx, txt, ann.maxWidth);
      const maxLineW = Math.max(
        fontSize,
        ...lines.map((l) => mctx.measureText(l).width)
      );
      return {
        x: ann.x1,
        y: ann.y1,
        w: Math.ceil(maxLineW),
        h: Math.ceil(Math.max(1, lines.length) * fontSize * 1.28),
      };
    }
    const lines = txt.split("\n");
    const maxChars = Math.max(2, ...lines.map((l) => l.length));
    return {
      x: ann.x1,
      y: ann.y1,
      w: ann.maxWidth ? Math.min(ann.maxWidth, maxChars * fontSize * 0.72) : maxChars * fontSize * 0.72,
      h: lines.length * fontSize * 1.28,
    };
  }
  const x = Math.min(ann.x1, ann.x2);
  const y = Math.min(ann.y1, ann.y2);
  return {
    x,
    y,
    w: Math.max(10, Math.abs(ann.x2 - ann.x1)),
    h: Math.max(10, Math.abs(ann.y2 - ann.y1)),
  };
}

function pointToSegmentDist(px: number, py: number, x1: number, y1: number, x2: number, y2: number): number {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const lenSq = dx * dx + dy * dy;
  if (lenSq < 1e-6) return Math.hypot(px - x1, py - y1);
  const t = Math.max(0, Math.min(1, ((px - x1) * dx + (py - y1) * dy) / lenSq));
  return Math.hypot(px - (x1 + t * dx), py - (y1 + t * dy));
}

export function hitTestAnnotationRadius(ann: Annotation, px: number, py: number, radius: number): boolean {
  if (ann.points && ann.points.length > 0) {
    const extra = toolBrushRadiusImg(ann.tool, ann.width);
    const threshold = radius + extra;
    if (ann.points.length === 1) {
      return Math.hypot(px - ann.points[0].x, py - ann.points[0].y) <= threshold;
    }
    for (let i = 1; i < ann.points.length; i++) {
      if (
        pointToSegmentDist(
          px,
          py,
          ann.points[i - 1].x,
          ann.points[i - 1].y,
          ann.points[i].x,
          ann.points[i].y
        ) <= threshold
      ) {
        return true;
      }
    }
    return false;
  }
  if (ann.tool === "line" || ann.tool === "arrow") {
    return pointToSegmentDist(px, py, ann.x1, ann.y1, ann.x2, ann.y2) <= radius + Math.max(6, ann.width);
  }
  if (ann.tool === "rect") {
    const x = Math.min(ann.x1, ann.x2);
    const y = Math.min(ann.y1, ann.y2);
    const w = Math.abs(ann.x2 - ann.x1);
    const h = Math.abs(ann.y2 - ann.y1);
    const pad = radius + ann.width / 2;
    if (ann.filled) {
      return px >= x - pad && px <= x + w + pad && py >= y - pad && py <= y + h + pad;
    }
    const nearLeft = pointToSegmentDist(px, py, x, y, x, y + h) <= pad;
    const nearRight = pointToSegmentDist(px, py, x + w, y, x + w, y + h) <= pad;
    const nearTop = pointToSegmentDist(px, py, x, y, x + w, y) <= pad;
    const nearBottom = pointToSegmentDist(px, py, x, y + h, x + w, y + h) <= pad;
    return nearLeft || nearRight || nearTop || nearBottom;
  }
  if (ann.tool === "ellipse") {
    const cx = (ann.x1 + ann.x2) / 2;
    const cy = (ann.y1 + ann.y2) / 2;
    const rx = Math.max(1, Math.abs(ann.x2 - ann.x1) / 2);
    const ry = Math.max(1, Math.abs(ann.y2 - ann.y1) / 2);
    const pad = radius + ann.width / 2;
    const ox = rx + pad;
    const oy = ry + pad;
    const outerNorm = ((px - cx) * (px - cx)) / (ox * ox) + ((py - cy) * (py - cy)) / (oy * oy);
    if (ann.filled) {
      return outerNorm <= 1;
    }
    if (outerNorm > 1) return false;
    const ix = rx - pad;
    const iy = ry - pad;
    if (ix <= 0 || iy <= 0) return true;
    const innerNorm = ((px - cx) * (px - cx)) / (ix * ix) + ((py - cy) * (py - cy)) / (iy * iy);
    return innerNorm >= 1;
  }
  const b = annotationBounds(ann);
  return px >= b.x - radius && px <= b.x + b.w + radius && py >= b.y - radius && py <= b.y + b.h + radius;
}

export function hitTestAnnotation(anns: Annotation[], px: number, py: number): Annotation | null {
  for (let i = anns.length - 1; i >= 0; i--) {
    if (hitTestAnnotationRadius(anns[i], px, py, 8)) {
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

export type AnnotationHandle =
  | "nw"
  | "n"
  | "ne"
  | "e"
  | "se"
  | "s"
  | "sw"
  | "w"
  | "start"
  | "end";

export function resizeAnnotation(
  orig: Annotation,
  origBounds: { x: number; y: number; w: number; h: number },
  handle: AnnotationHandle,
  px: number,
  py: number
): Annotation {
  if (orig.tool === "line" || orig.tool === "arrow") {
    if (handle === "start") {
      return { ...orig, x1: px, y1: py };
    }
    if (handle === "end") {
      return { ...orig, x2: px, y2: py };
    }
  }

  let x1 = origBounds.x;
  let y1 = origBounds.y;
  let x2 = origBounds.x + origBounds.w;
  let y2 = origBounds.y + origBounds.h;
  if (handle.includes("w")) x1 = px;
  if (handle.includes("e")) x2 = px;
  if (handle.includes("n")) y1 = py;
  if (handle.includes("s")) y2 = py;

  const nx = Math.min(x1, x2);
  const ny = Math.min(y1, y2);
  const nw = Math.max(12, Math.abs(x2 - x1));
  const nh = Math.max(12, Math.abs(y2 - y1));

  if (orig.tool === "rect" || orig.tool === "ellipse") {
    return { ...orig, x1: nx, y1: ny, x2: nx + nw, y2: ny + nh };
  }

  if (orig.tool === "text") {
    const isCorner = handle.length === 2;
    const scaleY = nh / Math.max(12, origBounds.h);
    const nextWidth = isCorner
      ? Math.max(2, Math.min(40, Math.round(orig.width * scaleY)))
      : orig.width;
    return {
      ...orig,
      x1: handle.includes("w") ? nx : orig.x1,
      y1: handle.includes("n") ? ny : orig.y1,
      maxWidth: Math.max(40, Math.round(nw)),
      width: nextWidth,
    };
  }

  if (orig.tool === "step") {
    const scale = Math.max(nw / Math.max(16, origBounds.w), nh / Math.max(16, origBounds.h));
    const nextWidth = Math.max(2, Math.min(24, Math.round(orig.width * scale)));
    return {
      ...orig,
      x1: nx + nw / 2,
      y1: ny + nh / 2,
      x2: nx + nw / 2,
      y2: ny + nh / 2,
      width: nextWidth,
    };
  }

  if (orig.points && orig.points.length > 0) {
    const sx = nw / Math.max(1, origBounds.w);
    const sy = nh / Math.max(1, origBounds.h);
    const scaledPoints = orig.points.map((p) => ({
      x: nx + (p.x - origBounds.x) * sx,
      y: ny + (p.y - origBounds.y) * sy,
    }));
    return {
      ...orig,
      x1: nx,
      y1: ny,
      x2: nx + nw,
      y2: ny + nh,
      points: scaledPoints,
    };
  }

  return orig;
}
