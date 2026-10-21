export type LiteSnapStitchFrame = {
  width: number;
  height: number;
  data: Uint8Array;
};

export type LiteSnapPreparedStitchFrame = LiteSnapStitchFrame & {
  sampleColumns: number;
  rowLuminance: Uint8Array;
  rowMinimum: Uint8Array;
  rowMaximum: Uint8Array;
  rowBackground: Uint8Array;
  rowColors: Uint8Array;
  foregroundDensity: number;
  foregroundContrast: number;
  smoothed?: LiteSnapPreparedStitchFrame;
};

export type LiteSnapStitchMatch = {
  overlap: number;
  appendedHeight: number;
  score: number;
  confident: boolean;
};

export type LiteSnapViewportSignature = {
  exact: LiteSnapPreparedStitchFrame;
  smooth: LiteSnapPreparedStitchFrame;
};

export type LiteSnapStitchDirection = "down" | "up";

export type LiteSnapDirectionalStitchMatch = LiteSnapStitchMatch & {
  direction: LiteSnapStitchDirection;
};

export type LiteSnapStitchRange = {
  currentTop: number;
  capturedTop: number;
  capturedBottom: number;
};

export type LiteSnapStitchRangeAdvance = {
  nextTop: number;
  nextBottom: number;
  prependHeight: number;
  appendHeight: number;
};

type OverlapScore = {
  score: number;
  detailRows: number;
};

const MAX_SAMPLE_ROWS = 128;
const MIN_SAMPLE_COLUMNS = 12;
const MAX_SAMPLE_COLUMNS = 48;
const MIN_DETAIL_ROWS = 4;
const MIN_OVERLAP_RATIO = 0.18;
// Manual mouse-wheel gestures often move WPS/Office documents by only a few
// text lines. Keep overlaps up to 99.5% so even a four-pixel movement can still
// be stitched; the score and best-vs-second-best margin continue to reject
// ambiguous stationary/repeating content.
const MAX_OVERLAP_RATIO = 0.995;
const EDGE_IGNORE_RATIO = 0.12;
const SIDE_IGNORE_RATIO = 0.06;
// Native Windows captures of the same text rows can differ by several gray
// levels because ClearType/subpixel composition is evaluated between frames.
// Real WPS/Office regression frames score around 14 while still resolving to a
// distinct seam, so allow that variance and continue relying on the runner-up
// margin below to reject ambiguous/repeating content.
const CONFIDENT_SCORE = 18;
const MIN_SCORE_MARGIN = 1.5;
const MIN_DISTINCT_SEAM_DISTANCE = 4;
const QUIET_SEAM_SCORE = 24;
const COARSE_OVERLAP_STEP = 4;
// Row subsampling makes the coarse score intentionally approximate. Keep a
// broad shortlist so a one-pixel/non-stride seam is never discarded before
// the exact pass, while still evaluating far fewer rows than a full scan.
const COARSE_CANDIDATE_COUNT = 64;
const COARSE_SIGNATURE_ROWS = 64;
const MIN_FOREGROUND_CONTRAST = 32;

function pixelLuminance(frame: LiteSnapStitchFrame, row: number, column: number): number {
  const x = Math.min(frame.width - 1, Math.max(0, column));
  const offset = (row * frame.width + x) * 4;
  return Math.round(
    frame.data[offset] * 0.2126 +
      frame.data[offset + 1] * 0.7152 +
      frame.data[offset + 2] * 0.0722
  );
}

function pixelColorDifference(
  left: LiteSnapStitchFrame,
  leftRow: number,
  right: LiteSnapStitchFrame,
  rightRow: number,
  column: number
): number {
  const leftOffset = (leftRow * left.width + column) * 4;
  const rightOffset = (rightRow * right.width + column) * 4;
  return (
    Math.abs((left.data[leftOffset] ?? 0) - (right.data[rightOffset] ?? 0)) +
    Math.abs((left.data[leftOffset + 1] ?? 0) - (right.data[rightOffset + 1] ?? 0)) +
    Math.abs((left.data[leftOffset + 2] ?? 0) - (right.data[rightOffset + 2] ?? 0))
  ) / 3;
}

function sampleStitchColor(frame: LiteSnapStitchFrame, row: number, column: number): number[] {
  // Remote-desktop scaling and video compression change individual text-edge
  // pixels between frames. Match a tiny Gaussian neighborhood instead of the
  // encoded pixel, while retaining the original bitmap for the exported image.
  const color = [0, 0, 0];
  const weights = [1, 4, 6, 4, 1];
  for (let dy = -2; dy <= 2; dy++) {
    const y = Math.max(0, Math.min(frame.height - 1, row + dy));
    for (let dx = -2; dx <= 2; dx++) {
      const x = Math.max(0, Math.min(frame.width - 1, column + dx));
      const offset = (y * frame.width + x) * 4;
      const weight = weights[dy + 2] * weights[dx + 2];
      for (let channel = 0; channel < 3; channel++) color[channel] += frame.data[offset + channel] * weight;
    }
  }
  return color.map(value => Math.round(value / 256));
}

export function prepareLiteSnapStitchFrame(
  frame: LiteSnapStitchFrame,
  smooth = false
): LiteSnapPreparedStitchFrame {
  const sampleColumns = Math.min(
    MAX_SAMPLE_COLUMNS,
    Math.max(MIN_SAMPLE_COLUMNS, Math.floor(Math.max(1, frame.width) / 32))
  );
  const rowLuminance = new Uint8Array(Math.max(0, frame.height) * sampleColumns);
  const rowMinimum = new Uint8Array(Math.max(0, frame.height));
  const rowMaximum = new Uint8Array(Math.max(0, frame.height));
  const rowBackground = new Uint8Array(Math.max(0, frame.height));
  const rowColors = new Uint8Array(Math.max(0, frame.height) * sampleColumns * 3);
  let foregroundPixels = 0;
  const foregroundContrast = smooth ? 24 : MIN_FOREGROUND_CONTRAST;
  const sideColumns = Math.ceil(sampleColumns * SIDE_IGNORE_RATIO);
  for (let row = 0; row < frame.height; row += 1) {
    let minimum = 255;
    let maximum = 0;
    for (let columnIndex = 0; columnIndex < sampleColumns; columnIndex += 1) {
      const column = Math.floor(((columnIndex + 0.5) * frame.width) / sampleColumns);
      const offset = (row * frame.width + column) * 4;
      const color = smooth ? sampleStitchColor(frame, row, column) : null;
      const red = color?.[0] ?? frame.data[offset];
      const green = color?.[1] ?? frame.data[offset + 1];
      const blue = color?.[2] ?? frame.data[offset + 2];
      const feature = (row * sampleColumns + columnIndex) * 3;
      rowColors[feature] = red;
      rowColors[feature + 1] = green;
      rowColors[feature + 2] = blue;
      const luminance = Math.round(red * .2126 + green * .7152 + blue * .0722);
      rowLuminance[row * sampleColumns + columnIndex] = luminance;
      if (columnIndex >= sideColumns && columnIndex < sampleColumns - sideColumns) {
        minimum = Math.min(minimum, luminance);
        maximum = Math.max(maximum, luminance);
      }
    }
    rowMinimum[row] = minimum;
    rowMaximum[row] = maximum;
    const values = rowLuminance.slice(row * sampleColumns + sideColumns, (row + 1) * sampleColumns - sideColumns);
    values.sort();
    rowBackground[row] = values[Math.floor(values.length / 2)];
    for (const value of values) if (Math.abs(value - rowBackground[row]) >= foregroundContrast) foregroundPixels++;
  }
  return {
    ...frame,
    sampleColumns,
    rowLuminance,
    rowMinimum,
    rowMaximum,
    rowBackground,
    rowColors,
    foregroundDensity: foregroundPixels / Math.max(1, frame.height * (sampleColumns - sideColumns * 2)),
    foregroundContrast
  };
}

function asPreparedFrame(frame: LiteSnapStitchFrame): LiteSnapPreparedStitchFrame {
  const candidate = frame as Partial<LiteSnapPreparedStitchFrame>;
  if (
    typeof candidate.sampleColumns === "number" &&
    candidate.rowLuminance instanceof Uint8Array &&
    candidate.rowMinimum instanceof Uint8Array &&
    candidate.rowMaximum instanceof Uint8Array &&
    candidate.rowBackground instanceof Uint8Array &&
    candidate.rowColors instanceof Uint8Array
  ) {
    return candidate as LiteSnapPreparedStitchFrame;
  }
  return prepareLiteSnapStitchFrame(frame);
}

// Count foreground detail rather than averaging it away into a mostly blank
// form. Fixed pale watermarks and white input backgrounds must not outvote the
// few text pixels that actually reveal the document's movement. A detailed row
// compared with a blank row is a mismatch, not a row to silently discard.
function compareDetailRow(
  previous: LiteSnapPreparedStitchFrame,
  sourceRow: number,
  next: LiteSnapPreparedStitchFrame,
  targetRow: number
): number | null {
  const columns = Math.min(previous.sampleColumns, next.sampleColumns);
  const sideColumns = Math.ceil(columns * SIDE_IGNORE_RATIO);
  let difference = 0;
  let count = 0;
  for (let index = sideColumns; index < columns - sideColumns; index++) {
    const source = previous.rowLuminance[sourceRow * previous.sampleColumns + index];
    const target = next.rowLuminance[targetRow * next.sampleColumns + index];
    if (Math.abs(source - previous.rowBackground[sourceRow]) < previous.foregroundContrast &&
        Math.abs(target - next.rowBackground[targetRow]) < next.foregroundContrast) continue;
    const sourceOffset = (sourceRow * previous.sampleColumns + index) * 3;
    const targetOffset = (targetRow * next.sampleColumns + index) * 3;
    difference += (
      Math.abs(previous.rowColors[sourceOffset] - next.rowColors[targetOffset]) +
      Math.abs(previous.rowColors[sourceOffset + 1] - next.rowColors[targetOffset + 1]) +
      Math.abs(previous.rowColors[sourceOffset + 2] - next.rowColors[targetOffset + 2])
    ) / 3;
    count++;
  }
  return count ? difference / count : null;
}

/**
 * Compare only rows that contain enough visual detail. Uniform dark editor
 * backgrounds and sticky app chrome can otherwise create many equally-good
 * overlaps and lead to a visibly misplaced seam.
 */
function compareOverlap(
  previous: LiteSnapStitchFrame,
  next: LiteSnapStitchFrame,
  overlap: number,
  maximumRows = MAX_SAMPLE_ROWS
): OverlapScore {
  const preparedPrevious = asPreparedFrame(previous);
  const preparedNext = asPreparedFrame(next);
  const previousEdgeIgnore = Math.round(previous.height * EDGE_IGNORE_RATIO);
  const nextEdgeIgnore = Math.round(next.height * EDGE_IGNORE_RATIO);
  const rows: number[] = [];
  const firstRow = Math.max(nextEdgeIgnore, overlap - previous.height + previousEdgeIgnore);
  const lastRow = Math.min(overlap - previousEdgeIgnore, next.height - nextEdgeIgnore);
  // Sample informative rows, not evenly spaced blank pixels. Near the bottom
  // of a form only one short label may remain; uniform row sampling can miss
  // that label entirely and match a repeated input border several fields away.
  for (let targetRow = firstRow; targetRow < lastRow; targetRow++) {
    const sourceRow = previous.height - overlap + targetRow;
    const sourceBackground = preparedPrevious.rowBackground[sourceRow];
    const targetBackground = preparedNext.rowBackground[targetRow];
    if (Math.max(
      preparedPrevious.rowMaximum[sourceRow] - sourceBackground,
      sourceBackground - preparedPrevious.rowMinimum[sourceRow],
      preparedNext.rowMaximum[targetRow] - targetBackground,
      targetBackground - preparedNext.rowMinimum[targetRow]
    ) >= Math.min(preparedPrevious.foregroundContrast, preparedNext.foregroundContrast)) rows.push(targetRow);
  }
  const sampleRows = Math.min(maximumRows, rows.length);
  let total = 0;
  let detailRows = 0;
  for (let rowIndex = 0; rowIndex < sampleRows; rowIndex += 1) {
    const targetRow = rows[Math.floor(rowIndex * rows.length / sampleRows)];
    const sourceRow = previous.height - overlap + targetRow;
    const difference = compareDetailRow(preparedPrevious, sourceRow, preparedNext, targetRow);
    if (difference === null) continue;
    total += difference;
    detailRows += 1;
  }

  return {
    score: detailRows > 0 ? total / detailRows : Number.POSITIVE_INFINITY,
    detailRows
  };
}

/**
 * Cheap row-signature comparison used only to shortlist seam neighborhoods.
 * It checks every possible overlap with up to 64 prepared rows, so a correct
 * non-stride seam cannot disappear merely because it falls between two
 * coarse grid points. The more expensive 128-row comparison still makes the
 * final confidence decision.
 */
function compareOverlapSignature(
  previous: LiteSnapPreparedStitchFrame,
  next: LiteSnapPreparedStitchFrame,
  overlap: number
): OverlapScore {
  return compareOverlap(previous, next, overlap, COARSE_SIGNATURE_ROWS);
}

export function createLiteSnapViewportSignature(frame: LiteSnapPreparedStitchFrame): LiteSnapViewportSignature {
  frame.smoothed ??= prepareLiteSnapStitchFrame(frame, true);
  // Cache descriptors, never a second full viewport bitmap per visited row.
  const compact = (value: LiteSnapPreparedStitchFrame): LiteSnapPreparedStitchFrame => ({ ...value, data: new Uint8Array(0), smoothed: undefined });
  return { exact: compact(frame), smooth: compact(frame.smoothed) };
}

export function matchLiteSnapVisitedViewport(signature: LiteSnapViewportSignature, next: LiteSnapPreparedStitchFrame): number {
  if (signature.exact.width !== next.width || signature.exact.height !== next.height) return Number.POSITIVE_INFINITY;
  const exact = compareOverlap(signature.exact, next, next.height);
  if (exact.detailRows >= MIN_DETAIL_ROWS && exact.score <= 2) return exact.score;
  next.smoothed ??= prepareLiteSnapStitchFrame(next, true);
  const smooth = compareOverlap(signature.smooth, next.smoothed, next.height);
  return smooth.detailRows >= MIN_DETAIL_ROWS && smooth.score <= 6 ? smooth.score : Number.POSITIVE_INFINITY;
}

/**
 * Finds a vertical overlap without depending on Electron. The outer 12% of a
 * capture is excluded from matching to reduce fixed browser/app chrome noise.
 * It rejects low-detail or ambiguous matches instead of guessing a seam.
 */
function matchPreparedVerticalFrames(
  previous: LiteSnapStitchFrame,
  next: LiteSnapStitchFrame
): LiteSnapStitchMatch {
  if (
    previous.width <= 0 ||
    previous.height <= 0 ||
    next.width <= 0 ||
    next.height <= 0 ||
    previous.data.length < previous.width * previous.height * 4 ||
    next.data.length < next.width * next.height * 4
  ) {
    return { overlap: 0, appendedHeight: 0, score: Number.POSITIVE_INFINITY, confident: false };
  }
  const preparedPrevious = asPreparedFrame(previous);
  const preparedNext = asPreparedFrame(next);

  if (previous.width === next.width && previous.height === next.height) {
    const identical = compareOverlap(preparedPrevious, preparedNext, previous.height);
    if (identical.detailRows >= MIN_DETAIL_ROWS && identical.score <= 1) {
      return {
        overlap: next.height,
        appendedHeight: 0,
        score: identical.score,
        confident: true
      };
    }
  }

  const comparableHeight = Math.min(previous.height, next.height);
  const lowerBound = Math.max(1, Math.round(comparableHeight * MIN_OVERLAP_RATIO));
  const upperBound = Math.max(lowerBound, Math.round(comparableHeight * MAX_OVERLAP_RATIO));
  const ignored = Math.round(comparableHeight * EDGE_IGNORE_RATIO);
  let bestOverlap = 0;
  let bestScore = Number.POSITIVE_INFINITY;
  let secondBestScore = Number.POSITIVE_INFINITY;
  const exactScores: Array<{ overlap: number; score: number }> = [];
  if (previous.width === next.width && previous.height === next.height) {
    // Re-encoding can make a stationary viewport miss the <= 1 fast path.
    // Keep zero motion in the same contest as every moved seam, otherwise a
    // tiny strip of scrollbar/watermark can invent a large reverse movement.
    const stationary = compareOverlap(preparedPrevious, preparedNext, previous.height);
    if (stationary.detailRows >= MIN_DETAIL_ROWS) exactScores.push({ overlap: previous.height, score: stationary.score });
  }
  const coarse: Array<{ overlap: number; score: number }> = [];
  for (
    let blockStart = lowerBound;
    blockStart <= upperBound;
    blockStart += COARSE_OVERLAP_STEP
  ) {
    for (
      let overlap = blockStart;
      overlap <= Math.min(upperBound, blockStart + COARSE_OVERLAP_STEP - 1);
      overlap += 1
    ) {
      if (overlap <= ignored || next.height - overlap <= 2) {
        continue;
      }
      const result = compareOverlapSignature(preparedPrevious, preparedNext, overlap);
      if (result.detailRows < 2 || !Number.isFinite(result.score)) {
        continue;
      }
      coarse.push({ overlap, score: result.score });
    }
  }
  const exactCandidates = new Set<number>();
  for (const candidate of coarse
    .sort((left, right) => left.score - right.score)
    .slice(0, COARSE_CANDIDATE_COUNT)) {
    for (
      let overlap = Math.max(lowerBound, candidate.overlap - COARSE_OVERLAP_STEP);
      overlap <= Math.min(upperBound, candidate.overlap + COARSE_OVERLAP_STEP);
      overlap += 1
    ) {
      exactCandidates.add(overlap);
    }
  }
  for (const overlap of exactCandidates) {
    if (overlap <= ignored || next.height - overlap <= 2) {
      continue;
    }
    const result = compareOverlap(preparedPrevious, preparedNext, overlap);
    if (result.detailRows < MIN_DETAIL_ROWS || !Number.isFinite(result.score)) {
      continue;
    }
    exactScores.push({ overlap, score: result.score });
  }
  exactScores.sort((left, right) =>
    left.score - right.score || right.overlap - left.overlap
  );
  const best = exactScores[0];
  if (best) {
    bestOverlap = best.overlap;
    bestScore = best.score;
    secondBestScore = exactScores.find(
      (candidate) =>
        Math.abs(candidate.overlap - bestOverlap) >= MIN_DISTINCT_SEAM_DISTANCE
    )?.score ?? Number.POSITIVE_INFINITY;
  }

  const appendedHeight = Math.max(0, next.height - bestOverlap);
  const sufficientlyDistinct =
    !Number.isFinite(secondBestScore) || secondBestScore - bestScore >= MIN_SCORE_MARGIN;
  return {
    overlap: bestOverlap,
    appendedHeight,
    score: bestScore,
    confident:
      bestOverlap > 0 &&
      (appendedHeight > 2 || bestOverlap === next.height) &&
      bestScore <= CONFIDENT_SCORE &&
      sufficientlyDistinct
  };
}

export function matchLiteSnapVerticalFrames(
  previous: LiteSnapStitchFrame,
  next: LiteSnapStitchFrame
): LiteSnapStitchMatch {
  if (previous.width <= 0 || previous.height <= 0 || next.width <= 0 || next.height <= 0 ||
      previous.data.length < previous.width * previous.height * 4 ||
      next.data.length < next.width * next.height * 4) {
    return { overlap: 0, appendedHeight: 0, score: Number.POSITIVE_INFINITY, confident: false };
  }
  const first = asPreparedFrame(previous);
  const second = asPreparedFrame(next);
  const exact = matchPreparedVerticalFrames(first, second);
  if (exact.confident || first.foregroundDensity > .25 || second.foregroundDensity > .25) return exact;
  // Keep exact pixel matching for ordinary/detailed images. Sparse remote
  // forms get a separate denoised pass, under the same confidence and distinct
  // seam requirements; a failed exact match is never accepted just by raising
  // its score threshold.
  first.smoothed ??= prepareLiteSnapStitchFrame(first, true);
  second.smoothed ??= prepareLiteSnapStitchFrame(second, true);
  const denoised = matchPreparedVerticalFrames(first.smoothed, second.smoothed);
  return denoised.confident ? denoised : exact;
}

/**
 * Matches a newly observed viewport in either vertical direction. Scrolling
 * down appends the new frame's tail; scrolling up prepends the new frame's
 * head. Once a session has selected a direction, callers can lock it to avoid
 * treating a brief reverse scroll as new content.
 */
export function matchLiteSnapVerticalFramesBidirectional(
  current: LiteSnapStitchFrame,
  next: LiteSnapStitchFrame,
  lockedDirection: LiteSnapStitchDirection | null = null
): LiteSnapDirectionalStitchMatch {
  if (lockedDirection === "down") {
    return { ...matchLiteSnapVerticalFrames(current, next), direction: "down" };
  }
  if (lockedDirection === "up") {
    return { ...matchLiteSnapVerticalFrames(next, current), direction: "up" };
  }

  const down = { ...matchLiteSnapVerticalFrames(current, next), direction: "down" as const };
  const up = { ...matchLiteSnapVerticalFrames(next, current), direction: "up" as const };
  if (down.confident && down.appendedHeight <= 2) {
    return down;
  }
  if (down.confident && !up.confident) {
    return down;
  }
  if (up.confident && !down.confident) {
    return up;
  }
  if (!down.confident && !up.confident) {
    return down.score <= up.score ? down : up;
  }

  const preferred = down.score <= up.score ? down : up;
  const alternate = preferred === down ? up : down;
  if (alternate.score - preferred.score < MIN_SCORE_MARGIN) {
    return { ...preferred, confident: false };
  }
  return preferred;
}

/**
 * Advances the current viewport through an already captured vertical range.
 * Returning through existing content produces no new pixels; crossing either
 * boundary reports only the unique rows that should be prepended/appended.
 */
export function advanceLiteSnapStitchRange(
  range: LiteSnapStitchRange,
  direction: LiteSnapStitchDirection,
  movement: number,
  frameHeight: number
): LiteSnapStitchRangeAdvance {
  const safeMovement = Math.max(0, Math.round(movement));
  const safeFrameHeight = Math.max(1, Math.round(frameHeight));
  const nextTop = range.currentTop + (direction === "down" ? safeMovement : -safeMovement);
  const nextBottom = nextTop + safeFrameHeight;
  return {
    nextTop,
    nextBottom,
    prependHeight: Math.max(
      0,
      Math.min(safeFrameHeight, Math.round(range.capturedTop - nextTop))
    ),
    appendHeight: Math.max(
      0,
      Math.min(safeFrameHeight, Math.round(nextBottom - range.capturedBottom))
    )
  };
}

function seamRowScore(frame: LiteSnapStitchFrame, row: number): number {
  const sampleColumns = Math.min(
    64,
    Math.max(MIN_SAMPLE_COLUMNS, Math.floor(frame.width / 24))
  );
  const previousRow = Math.max(0, row - 1);
  const nextRow = Math.min(frame.height - 1, row + 1);
  let minimum = 255;
  let maximum = 0;
  let neighborDifference = 0;
  for (let index = 0; index < sampleColumns; index += 1) {
    const column = Math.floor(((index + 0.5) * frame.width) / sampleColumns);
    const value = pixelLuminance(frame, row, column);
    minimum = Math.min(minimum, value);
    maximum = Math.max(maximum, value);
    neighborDifference +=
      (Math.abs(value - pixelLuminance(frame, previousRow, column)) +
        Math.abs(value - pixelLuminance(frame, nextRow, column))) /
      2;
  }
  return maximum - minimum + neighborDifference / sampleColumns;
}

/**
 * Moves a stitch boundary by at most maxShift rows toward a visually quiet
 * line. Downward appends may move upward into existing overlap; upward
 * prepends may move downward. If no genuinely quiet row exists, the exact
 * matched boundary is retained.
 */
export function findLiteSnapQuietSeamRow(
  frame: LiteSnapStitchFrame,
  boundary: number,
  direction: LiteSnapStitchDirection,
  maxShift = 48
): number {
  if (
    frame.width <= 0 ||
    frame.height <= 1 ||
    frame.data.length < frame.width * frame.height * 4
  ) {
    return Math.max(0, Math.round(boundary));
  }
  const exact = Math.max(1, Math.min(frame.height - 1, Math.round(boundary)));
  const shift = Math.max(0, Math.round(maxShift));
  const start = direction === "down" ? exact : Math.min(frame.height - 1, exact + shift);
  const end = direction === "down" ? Math.max(1, exact - shift) : exact;
  const step = direction === "down" ? -1 : 1;
  let bestRow = exact;
  let bestScore = seamRowScore(frame, exact);
  for (let row = exact; direction === "down" ? row >= end : row <= start; row += step) {
    const score = seamRowScore(frame, row);
    if (score < bestScore) {
      bestScore = score;
      bestRow = row;
    }
  }
  return bestScore <= QUIET_SEAM_SCORE ? bestRow : exact;
}

/**
 * Place the join inside the overlap's scrolling body in both viewports.
 * Joining at the new content's outer edge repeats a sticky header on upward
 * captures and a sticky footer on downward captures. Replacing some verified
 * overlap removes that old chrome while retaining the new frame's outer copy.
 */
export function findLiteSnapContentSeamRow(
  frame: LiteSnapStitchFrame,
  uniqueHeight: number,
  direction: LiteSnapStitchDirection,
  reference: { frame: LiteSnapStitchFrame; movement: number }
): number | null {
  const unique = Math.round(uniqueHeight);
  const movement = Math.round(reference.movement);
  const previous = reference.frame;
  if (!Number.isFinite(unique) || !Number.isFinite(movement) || unique <= 0 ||
      movement < unique || movement >= frame.height || previous.width !== frame.width ||
      previous.height !== frame.height || frame.width <= 0 ||
      frame.data.length < frame.width * frame.height * 4 ||
      previous.data.length < previous.width * previous.height * 4) return null;
  const edge = Math.max(2, Math.round(frame.height * EDGE_IGNORE_RATIO));
  // A revisit may add fewer rows than the actual movement. Compare only the
  // region shared with the previous observation, rather than assuming that
  // all of the already captured output came from that observation.
  const first = direction === "up" ? movement + edge : edge;
  const last = direction === "up" ? frame.height - edge : frame.height - movement - edge;
  if (first > last) return null;
  const middle = Math.round((first + last) / 2);
  const offset = direction === "down" ? movement : -movement;
  let bestRow = middle;
  let bestScore = Number.POSITIVE_INFINITY;
  for (let row = Math.max(first, middle - 72); row <= Math.min(last, middle + 72); row++) {
    const score = contentSeamBandScore(frame, previous, row, row + offset) + Math.abs(row - middle) * .03;
    if (score < bestScore) {
      bestScore = score;
      bestRow = row;
    }
  }
  return Number.isFinite(bestScore) ? bestRow : null;
}

function contentSeamBandScore(
  next: LiteSnapStitchFrame,
  previous: LiteSnapStitchFrame,
  nextRow: number,
  previousRow: number
): number {
  const columns = Math.min(64, Math.max(MIN_SAMPLE_COLUMNS, Math.floor(next.width / 24)));
  const side = Math.ceil(columns * SIDE_IGNORE_RATIO);
  let variation = 0;
  let disagreement = 0;
  let samples = 0;
  for (let index = side; index < columns - side; index++) {
    const x = Math.floor(((index + .5) * next.width) / columns);
    for (let channel = 0; channel < 3; channel++) {
      let nextMin = 255, nextMax = 0, previousMin = 255, previousMax = 0;
      // A thin horizontal border is uniform across its own row. Inspect both
      // sides of the cut so that a 1-2px border cannot look like blank space.
      for (let dy = -2; dy <= 1; dy++) {
        const left = next.data[((nextRow + dy) * next.width + x) * 4 + channel];
        const right = previous.data[((previousRow + dy) * previous.width + x) * 4 + channel];
        nextMin = Math.min(nextMin, left);
        nextMax = Math.max(nextMax, left);
        previousMin = Math.min(previousMin, right);
        previousMax = Math.max(previousMax, right);
        disagreement += Math.abs(left - right) / 4;
      }
      variation += ((nextMax - nextMin) + (previousMax - previousMin)) / 2;
      samples++;
    }
  }
  // Preserve raw pixels. Choose a stable shared boundary instead of erasing
  // a line that could be a genuine rule in the document.
  return samples ? (variation + disagreement * 3) / samples : Number.POSITIVE_INFINITY;
}
