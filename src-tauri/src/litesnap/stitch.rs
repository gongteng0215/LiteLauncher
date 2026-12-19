//! Bidirectional vertical image stitcher for LiteSnap long screenshots.
//! Ported from LiteLauncher's proven detail-row foreground matcher (`litesnap-stitch.ts`).
//! All pixel buffers are top-down RGBA (4 bytes per pixel).

pub const MAX_STITCH_HEIGHT: u32 = 24_000;

const MAX_SAMPLE_ROWS: usize = 128;
const MIN_SAMPLE_COLUMNS: usize = 12;
const MAX_SAMPLE_COLUMNS: usize = 48;
const MIN_DETAIL_ROWS: usize = 4;
const MIN_OVERLAP_RATIO: f64 = 0.18;
// Allow overlaps up to 99.5% so even a 4px manual wheel tick stitches cleanly.
const MAX_OVERLAP_RATIO: f64 = 0.995;
const EDGE_IGNORE_RATIO: f64 = 0.12;
const SIDE_IGNORE_RATIO: f64 = 0.06;
// ClearType / subpixel differences between native Windows frames can score up to ~14
// while still resolving to a sharp seam; runner-up margin rejects ambiguous content.
const CONFIDENT_SCORE: f64 = 18.0;
const MIN_SCORE_MARGIN: f64 = 1.5;
const MIN_DISTINCT_SEAM_DISTANCE: usize = 4;
const COARSE_OVERLAP_STEP: usize = 4;
const COARSE_CANDIDATE_COUNT: usize = 64;
const COARSE_SIGNATURE_ROWS: usize = 64;
const MIN_FOREGROUND_CONTRAST: i32 = 32;
const SMOOTH_FOREGROUND_CONTRAST: i32 = 24;
const MAX_VISITED_VIEWPORTS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchDirection {
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchOutcome {
    Appended { added_rows: u32 },
    Prepended { added_rows: u32 },
    Revisited,
    Duplicate,
    NoMatch,
    LimitReached,
}

#[derive(Debug, Clone, Copy)]
struct OverlapScore {
    score: f64,
    detail_rows: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct StitchMatch {
    pub overlap: usize,
    pub appended_height: usize,
    pub score: f64,
    pub confident: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct DirectionalStitchMatch {
    #[allow(dead_code)]
    pub overlap: usize,
    pub appended_height: usize,
    pub score: f64,
    pub confident: bool,
    pub direction: StitchDirection,
}

#[derive(Clone)]
struct PreparedFrame {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    sample_columns: usize,
    row_luminance: Vec<u8>,
    row_minimum: Vec<u8>,
    row_maximum: Vec<u8>,
    row_background: Vec<u8>,
    row_colors: Vec<u8>,
    foreground_density: f64,
    foreground_contrast: i32,
    smoothed: Option<Box<PreparedFrame>>,
}

struct ViewportSignature {
    exact: PreparedFrame,
    smooth: Option<PreparedFrame>,
}

impl PreparedFrame {
    fn from_rgba(width: usize, height: usize, rgba: Vec<u8>, smooth: bool) -> Self {
        let sample_columns = (width.max(1) / 32).clamp(MIN_SAMPLE_COLUMNS, MAX_SAMPLE_COLUMNS);
        let mut row_luminance = vec![0u8; height * sample_columns];
        let mut row_minimum = vec![255u8; height];
        let mut row_maximum = vec![0u8; height];
        let mut row_background = vec![0u8; height];
        let mut row_colors = vec![0u8; height * sample_columns * 3];

        let foreground_contrast = if smooth {
            SMOOTH_FOREGROUND_CONTRAST
        } else {
            MIN_FOREGROUND_CONTRAST
        };
        let side_columns = ((sample_columns as f64) * SIDE_IGNORE_RATIO).ceil() as usize;
        let interior_start = side_columns.min(sample_columns);
        let interior_end = sample_columns.saturating_sub(side_columns).max(interior_start);
        let interior_count = interior_end.saturating_sub(interior_start);

        let mut col_xs = Vec::with_capacity(sample_columns);
        for c in 0..sample_columns {
            let x = ((((c as f64) + 0.5) * (width as f64)) / (sample_columns as f64)).floor()
                as usize;
            col_xs.push(x.min(width.saturating_sub(1)));
        }

        let mut foreground_pixels = 0usize;
        let mut median_buf = Vec::with_capacity(interior_count.max(1));

        for row in 0..height {
            let mut minimum = 255u8;
            let mut maximum = 0u8;
            let lum_row_off = row * sample_columns;
            let col_row_off = lum_row_off * 3;
            let px_row_off = row * width * 4;

            for (c_idx, &x) in col_xs.iter().enumerate() {
                let (r, g, b) = if smooth {
                    sample_gaussian_5x5(&rgba, width, height, row, x)
                } else {
                    let off = px_row_off + x * 4;
                    (rgba[off], rgba[off + 1], rgba[off + 2])
                };
                let feat = col_row_off + c_idx * 3;
                row_colors[feat] = r;
                row_colors[feat + 1] = g;
                row_colors[feat + 2] = b;

                let lum = ((r as f64) * 0.2126 + (g as f64) * 0.7152 + (b as f64) * 0.0722)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                row_luminance[lum_row_off + c_idx] = lum;

                if c_idx >= interior_start && c_idx < interior_end {
                    if lum < minimum {
                        minimum = lum;
                    }
                    if lum > maximum {
                        maximum = lum;
                    }
                }
            }

            row_minimum[row] = minimum;
            row_maximum[row] = maximum;

            if interior_count > 0 {
                median_buf.clear();
                median_buf.extend_from_slice(
                    &row_luminance[lum_row_off + interior_start..lum_row_off + interior_end],
                );
                median_buf.sort_unstable();
                let bg = median_buf[median_buf.len() / 2];
                row_background[row] = bg;
                let bg_i = bg as i32;
                for &v in &median_buf {
                    if (v as i32 - bg_i).abs() >= foreground_contrast {
                        foreground_pixels += 1;
                    }
                }
            }
        }

        let denom = (height * interior_count).max(1) as f64;
        Self {
            width,
            height,
            rgba,
            sample_columns,
            row_luminance,
            row_minimum,
            row_maximum,
            row_background,
            row_colors,
            foreground_density: (foreground_pixels as f64) / denom,
            foreground_contrast,
            smoothed: None,
        }
    }

    fn ensure_smoothed(&mut self) {
        if self.smoothed.is_none() && !self.rgba.is_empty() {
            let sm = Self::from_rgba(self.width, self.height, self.rgba.clone(), true);
            self.smoothed = Some(Box::new(sm));
        }
    }

    fn compact_clone(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            rgba: Vec::new(),
            sample_columns: self.sample_columns,
            row_luminance: self.row_luminance.clone(),
            row_minimum: self.row_minimum.clone(),
            row_maximum: self.row_maximum.clone(),
            row_background: self.row_background.clone(),
            row_colors: self.row_colors.clone(),
            foreground_density: self.foreground_density,
            foreground_contrast: self.foreground_contrast,
            smoothed: None,
        }
    }

    fn to_signature(&mut self) -> ViewportSignature {
        let exact = self.compact_clone();
        let smooth = self.smoothed.as_ref().map(|s| s.compact_clone());
        ViewportSignature { exact, smooth }
    }
}

fn sample_gaussian_5x5(
    rgba: &[u8],
    width: usize,
    height: usize,
    row: usize,
    col: usize,
) -> (u8, u8, u8) {
    const WEIGHTS: [u32; 5] = [1, 4, 6, 4, 1];
    let mut sum_r = 0u32;
    let mut sum_g = 0u32;
    let mut sum_b = 0u32;
    let max_y = (height - 1) as isize;
    let max_x = (width - 1) as isize;
    for dy in -2isize..=2 {
        let y = (row as isize + dy).clamp(0, max_y) as usize;
        let wy = WEIGHTS[(dy + 2) as usize];
        let row_off = y * width * 4;
        for dx in -2isize..=2 {
            let x = (col as isize + dx).clamp(0, max_x) as usize;
            let w = wy * WEIGHTS[(dx + 2) as usize];
            let off = row_off + x * 4;
            sum_r += rgba[off] as u32 * w;
            sum_g += rgba[off + 1] as u32 * w;
            sum_b += rgba[off + 2] as u32 * w;
        }
    }
    (
        ((sum_r + 128) >> 8).min(255) as u8,
        ((sum_g + 128) >> 8).min(255) as u8,
        ((sum_b + 128) >> 8).min(255) as u8,
    )
}

#[inline]
fn compare_detail_row(
    previous: &PreparedFrame,
    source_row: usize,
    next: &PreparedFrame,
    target_row: usize,
) -> Option<f64> {
    let columns = previous.sample_columns.min(next.sample_columns);
    let side_columns = ((columns as f64) * SIDE_IGNORE_RATIO).ceil() as usize;
    let end_col = columns.saturating_sub(side_columns);
    if side_columns >= end_col {
        return None;
    }

    let prev_bg = previous.row_background[source_row] as i32;
    let next_bg = next.row_background[target_row] as i32;
    let prev_contrast = previous.foreground_contrast;
    let next_contrast = next.foreground_contrast;
    let prev_lum_base = source_row * previous.sample_columns;
    let next_lum_base = target_row * next.sample_columns;

    let mut difference = 0.0f64;
    let mut count = 0usize;

    for idx in side_columns..end_col {
        let s_lum = previous.row_luminance[prev_lum_base + idx] as i32;
        let t_lum = next.row_luminance[next_lum_base + idx] as i32;
        if (s_lum - prev_bg).abs() < prev_contrast && (t_lum - next_bg).abs() < next_contrast {
            continue;
        }
        let s_off = (prev_lum_base + idx) * 3;
        let t_off = (next_lum_base + idx) * 3;
        let dr = previous.row_colors[s_off].abs_diff(next.row_colors[t_off]) as f64;
        let dg = previous.row_colors[s_off + 1].abs_diff(next.row_colors[t_off + 1]) as f64;
        let db = previous.row_colors[s_off + 2].abs_diff(next.row_colors[t_off + 2]) as f64;
        difference += (dr + dg + db) / 3.0;
        count += 1;
    }

    if count > 0 {
        Some(difference / count as f64)
    } else {
        None
    }
}

fn compare_overlap(
    previous: &PreparedFrame,
    next: &PreparedFrame,
    overlap: usize,
    maximum_rows: usize,
) -> OverlapScore {
    let prev_edge = ((previous.height as f64) * EDGE_IGNORE_RATIO).round() as isize;
    let next_edge = ((next.height as f64) * EDGE_IGNORE_RATIO).round() as isize;
    let ov_i = overlap as isize;
    let ph_i = previous.height as isize;
    let nh_i = next.height as isize;

    let first_row = next_edge.max(ov_i - ph_i + prev_edge).max(0) as usize;
    let last_row = (ov_i - prev_edge).min(nh_i - next_edge).max(0) as usize;
    if first_row >= last_row {
        return OverlapScore {
            score: f64::INFINITY,
            detail_rows: 0,
        };
    }

    let min_contrast = previous.foreground_contrast.min(next.foreground_contrast);
    let mut rows = Vec::with_capacity((last_row - first_row).min(256));
    let source_base = previous.height as isize - ov_i;

    for target_row in first_row..last_row {
        let source_row = (source_base + target_row as isize) as usize;
        let s_bg = previous.row_background[source_row] as i32;
        let t_bg = next.row_background[target_row] as i32;
        let max_dev = (previous.row_maximum[source_row] as i32 - s_bg)
            .max(s_bg - previous.row_minimum[source_row] as i32)
            .max(next.row_maximum[target_row] as i32 - t_bg)
            .max(t_bg - next.row_minimum[target_row] as i32);
        if max_dev >= min_contrast {
            rows.push(target_row);
        }
    }

    let sample_rows = maximum_rows.min(rows.len());
    if sample_rows == 0 {
        return OverlapScore {
            score: f64::INFINITY,
            detail_rows: 0,
        };
    }

    let mut total = 0.0f64;
    let mut detail_rows = 0usize;
    for r_idx in 0..sample_rows {
        let target_row = rows[(r_idx * rows.len()) / sample_rows];
        let source_row = (source_base + target_row as isize) as usize;
        if let Some(diff) = compare_detail_row(previous, source_row, next, target_row) {
            total += diff;
            detail_rows += 1;
        }
    }

    OverlapScore {
        score: if detail_rows > 0 {
            total / detail_rows as f64
        } else {
            f64::INFINITY
        },
        detail_rows,
    }
}

fn match_prepared_vertical_frames(
    previous: &PreparedFrame,
    next: &PreparedFrame,
) -> StitchMatch {
    if previous.width == 0 || previous.height == 0 || next.width == 0 || next.height == 0 {
        return StitchMatch {
            overlap: 0,
            appended_height: 0,
            score: f64::INFINITY,
            confident: false,
        };
    }

    if previous.width == next.width && previous.height == next.height {
        let identical = compare_overlap(previous, next, previous.height, MAX_SAMPLE_ROWS);
        if identical.detail_rows >= MIN_DETAIL_ROWS && identical.score <= 1.0 {
            return StitchMatch {
                overlap: next.height,
                appended_height: 0,
                score: identical.score,
                confident: true,
            };
        }
    }

    let comparable_height = previous.height.min(next.height);
    let lower_bound = ((comparable_height as f64) * MIN_OVERLAP_RATIO)
        .round()
        .max(1.0) as usize;
    let upper_bound = (((comparable_height as f64) * MAX_OVERLAP_RATIO).round() as usize)
        .max(lower_bound)
        .min(comparable_height);
    let ignored = ((comparable_height as f64) * EDGE_IGNORE_RATIO).round() as usize;

    let mut exact_scores: Vec<(usize, f64)> = Vec::new();
    if previous.width == next.width && previous.height == next.height {
        let stationary = compare_overlap(previous, next, previous.height, MAX_SAMPLE_ROWS);
        if stationary.detail_rows >= MIN_DETAIL_ROWS && stationary.score.is_finite() {
            exact_scores.push((previous.height, stationary.score));
        }
    }

    let mut coarse: Vec<(usize, f64)> = Vec::with_capacity(upper_bound.saturating_sub(lower_bound));
    for overlap in lower_bound..=upper_bound {
        if overlap <= ignored || next.height.saturating_sub(overlap) <= 2 {
            continue;
        }
        let result = compare_overlap(previous, next, overlap, COARSE_SIGNATURE_ROWS);
        if result.detail_rows >= 2 && result.score.is_finite() {
            coarse.push((overlap, result.score));
        }
    }

    coarse.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut candidate_mask = vec![false; upper_bound + 1];
    for &(ov, _) in coarse.iter().take(COARSE_CANDIDATE_COUNT) {
        let lo = ov.saturating_sub(COARSE_OVERLAP_STEP).max(lower_bound);
        let hi = (ov + COARSE_OVERLAP_STEP).min(upper_bound);
        for cand in lo..=hi {
            candidate_mask[cand] = true;
        }
    }

    for overlap in lower_bound..=upper_bound {
        if !candidate_mask[overlap] {
            continue;
        }
        if overlap <= ignored || next.height.saturating_sub(overlap) <= 2 {
            continue;
        }
        let result = compare_overlap(previous, next, overlap, MAX_SAMPLE_ROWS);
        if result.detail_rows >= MIN_DETAIL_ROWS && result.score.is_finite() {
            exact_scores.push((overlap, result.score));
        }
    }

    exact_scores.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)));

    let (best_overlap, best_score, second_best_score) = if let Some(&(bo, bs)) = exact_scores.first()
    {
        let second = exact_scores
            .iter()
            .find(|&&(ov, _)| ov.abs_diff(bo) >= MIN_DISTINCT_SEAM_DISTANCE)
            .map(|&(_, s)| s)
            .unwrap_or(f64::INFINITY);
        (bo, bs, second)
    } else {
        (0, f64::INFINITY, f64::INFINITY)
    };

    let appended_height = next.height.saturating_sub(best_overlap);
    let sufficiently_distinct =
        !second_best_score.is_finite() || (second_best_score - best_score) >= MIN_SCORE_MARGIN;
    let confident = best_overlap > 0
        && (appended_height > 2 || best_overlap == next.height)
        && best_score <= CONFIDENT_SCORE
        && sufficiently_distinct;

    StitchMatch {
        overlap: best_overlap,
        appended_height,
        score: best_score,
        confident,
    }
}

fn match_vertical_frames(
    previous: &mut PreparedFrame,
    next: &mut PreparedFrame,
) -> StitchMatch {
    let exact = match_prepared_vertical_frames(previous, next);
    if exact.confident || previous.foreground_density > 0.25 || next.foreground_density > 0.25 {
        return exact;
    }
    previous.ensure_smoothed();
    next.ensure_smoothed();
    if let (Some(ps), Some(ns)) = (previous.smoothed.as_deref(), next.smoothed.as_deref()) {
        let denoised = match_prepared_vertical_frames(ps, ns);
        if denoised.confident {
            return denoised;
        }
    }
    exact
}

fn match_bidirectional(
    current: &mut PreparedFrame,
    next: &mut PreparedFrame,
) -> DirectionalStitchMatch {
    let down = match_vertical_frames(current, next);
    let up = match_vertical_frames(next, current);

    let to_dir = |m: StitchMatch, direction: StitchDirection| DirectionalStitchMatch {
        overlap: m.overlap,
        appended_height: m.appended_height,
        score: m.score,
        confident: m.confident,
        direction,
    };

    if down.confident && down.appended_height <= 2 {
        return to_dir(down, StitchDirection::Down);
    }
    if down.confident && !up.confident {
        return to_dir(down, StitchDirection::Down);
    }
    if up.confident && !down.confident {
        return to_dir(up, StitchDirection::Up);
    }
    if !down.confident && !up.confident {
        return if down.score <= up.score {
            to_dir(down, StitchDirection::Down)
        } else {
            to_dir(up, StitchDirection::Up)
        };
    }

    let (preferred, alternate) = if down.score <= up.score {
        (to_dir(down, StitchDirection::Down), up)
    } else {
        (to_dir(up, StitchDirection::Up), down)
    };

    if alternate.score - preferred.score < MIN_SCORE_MARGIN {
        DirectionalStitchMatch {
            confident: false,
            ..preferred
        }
    } else {
        preferred
    }
}

fn match_visited_viewport(sig: &ViewportSignature, next: &mut PreparedFrame) -> f64 {
    if sig.exact.width != next.width || sig.exact.height != next.height {
        return f64::INFINITY;
    }
    let exact = compare_overlap(&sig.exact, next, next.height, MAX_SAMPLE_ROWS);
    if exact.detail_rows >= MIN_DETAIL_ROWS && exact.score <= 2.0 {
        return exact.score;
    }
    if let Some(ref smooth_sig) = sig.smooth {
        next.ensure_smoothed();
        if let Some(ref smooth_next) = next.smoothed {
            let smooth = compare_overlap(smooth_sig, smooth_next, next.height, MAX_SAMPLE_ROWS);
            if smooth.detail_rows >= MIN_DETAIL_ROWS && smooth.score <= 6.0 {
                return smooth.score;
            }
        }
    }
    f64::INFINITY
}

fn content_seam_band_score(
    next_rgba: &[u8],
    prev_rgba: &[u8],
    width: usize,
    next_row: usize,
    prev_row: usize,
) -> f64 {
    let columns = (width / 24).clamp(MIN_SAMPLE_COLUMNS, 64);
    let side = ((columns as f64) * SIDE_IGNORE_RATIO).ceil() as usize;
    let end_col = columns.saturating_sub(side);
    let mut variation = 0.0f64;
    let mut disagreement = 0.0f64;
    let mut samples = 0usize;

    for idx in side..end_col {
        let x = ((((idx as f64) + 0.5) * (width as f64)) / (columns as f64)).floor() as usize;
        let x = x.min(width - 1);
        for channel in 0..3 {
            let mut next_min = 255u8;
            let mut next_max = 0u8;
            let mut prev_min = 255u8;
            let mut prev_max = 0u8;
            for dy in -2isize..=1 {
                let nr = (next_row as isize + dy) as usize;
                let pr = (prev_row as isize + dy) as usize;
                let l = next_rgba[(nr * width + x) * 4 + channel];
                let r = prev_rgba[(pr * width + x) * 4 + channel];
                if l < next_min {
                    next_min = l;
                }
                if l > next_max {
                    next_max = l;
                }
                if r < prev_min {
                    prev_min = r;
                }
                if r > prev_max {
                    prev_max = r;
                }
                disagreement += l.abs_diff(r) as f64 / 4.0;
            }
            variation += ((next_max - next_min) as f64 + (prev_max - prev_min) as f64) / 2.0;
            samples += 1;
        }
    }

    if samples > 0 {
        (variation + disagreement * 3.0) / samples as f64
    } else {
        f64::INFINITY
    }
}

/// Finds a clean join row inside the scrolling body (avoiding sticky headers on upward
/// captures and sticky footers on downward captures).
fn find_content_seam_row(
    next_rgba: &[u8],
    prev_rgba: &[u8],
    width: usize,
    height: usize,
    unique_height: usize,
    movement: usize,
    direction: StitchDirection,
) -> Option<usize> {
    if unique_height == 0 || movement < unique_height || movement >= height || width == 0 {
        return None;
    }
    let edge = ((height as f64) * EDGE_IGNORE_RATIO).round().max(2.0) as usize;
    let (first, last) = match direction {
        StitchDirection::Up => (movement + edge, height.saturating_sub(edge)),
        StitchDirection::Down => (edge, height.saturating_sub(movement + edge)),
    };
    if first > last || first < 2 || last + 2 >= height {
        return None;
    }
    let middle = (first + last) / 2;
    let search_lo = first.max(middle.saturating_sub(72));
    let search_hi = last.min(middle + 72);

    let mut best_row = middle;
    let mut best_score = f64::INFINITY;
    for row in search_lo..=search_hi {
        let prev_row = match direction {
            StitchDirection::Down => row + movement,
            StitchDirection::Up => row - movement,
        };
        if prev_row < 2 || prev_row + 2 >= height {
            continue;
        }
        let score = content_seam_band_score(next_rgba, prev_rgba, width, row, prev_row)
            + (row.abs_diff(middle) as f64) * 0.03;
        if score < best_score {
            best_score = score;
            best_row = row;
        }
    }

    if best_score.is_finite() {
        Some(best_row)
    } else {
        None
    }
}

pub struct StitchBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub frame_count: u32,
    frame_height: usize,
    current_frame: PreparedFrame,
    current_top: i64,
    captured_top: i64,
    captured_bottom: i64,
    visited_viewports: Vec<(i64, ViewportSignature)>,
}

impl StitchBuffer {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        let w = width as usize;
        let h = height as usize;
        let mut initial = PreparedFrame::from_rgba(w, h, rgba.clone(), false);
        let initial_sig = initial.to_signature();
        Self {
            width,
            height,
            rgba,
            frame_count: 1,
            frame_height: h,
            current_frame: initial,
            current_top: 0,
            captured_top: 0,
            captured_bottom: h as i64,
            visited_viewports: vec![(0, initial_sig)],
        }
    }

    pub fn merge_frame(&mut self, frame_rgba: &[u8], frame_h: u32) -> StitchOutcome {
        let w = self.width as usize;
        let fh = frame_h as usize;
        if w < 16 || fh < 32 || fh != self.frame_height || frame_rgba.len() != w * fh * 4 {
            return StitchOutcome::NoMatch;
        }
        if self.height >= MAX_STITCH_HEIGHT {
            return StitchOutcome::LimitReached;
        }

        // Exact byte-level equality fast path avoids preparing descriptors on stationary frames.
        if frame_rgba == self.current_frame.rgba.as_slice() {
            return StitchOutcome::Duplicate;
        }

        let mut next = PreparedFrame::from_rgba(w, fh, frame_rgba.to_vec(), false);

        // 1. Primary bidirectional match against the latest observed viewport.
        let mut matched = match_bidirectional(&mut self.current_frame, &mut next);
        let mut base_top = self.current_top;
        let mut reference_rgba: Option<Vec<u8>> = None;

        if matched.confident {
            if matched.appended_height <= 2 {
                return StitchOutcome::Duplicate;
            }
            reference_rgba = Some(self.current_frame.rgba.clone());
        } else {
            // 2. Check if user jumped back to a previously visited viewport.
            let mut best_visited: Option<(i64, f64)> = None;
            for (top, sig) in &self.visited_viewports {
                let s = match_visited_viewport(sig, &mut next);
                if s.is_finite() {
                    if best_visited.map_or(true, |(_, bs)| s < bs) {
                        best_visited = Some((*top, s));
                    }
                }
            }
            if let Some((vtop, _)) = best_visited {
                self.current_top = vtop;
                self.current_frame = next;
                return StitchOutcome::Revisited;
            }

            // 3. Fallback: try matching directly against the stitched bottom/top boundary
            //    in case one fast wheel tick skipped past an intermediate frame.
            let sh = self.height as usize;
            let row_bytes = w * 4;
            if sh > fh {
                let tail_rgba = self.rgba[(sh - fh) * row_bytes..].to_vec();
                let mut tail_frame = PreparedFrame::from_rgba(w, fh, tail_rgba.clone(), false);
                let tail_down = match_vertical_frames(&mut tail_frame, &mut next);
                if tail_down.confident && tail_down.appended_height > 2 {
                    matched = DirectionalStitchMatch {
                        overlap: tail_down.overlap,
                        appended_height: tail_down.appended_height,
                        score: tail_down.score,
                        confident: true,
                        direction: StitchDirection::Down,
                    };
                    base_top = self.captured_bottom - fh as i64;
                    reference_rgba = Some(tail_rgba);
                } else {
                    let head_rgba = self.rgba[..fh * row_bytes].to_vec();
                    let mut head_frame = PreparedFrame::from_rgba(w, fh, head_rgba.clone(), false);
                    let head_up = match_vertical_frames(&mut next, &mut head_frame);
                    if head_up.confident && head_up.appended_height > 2 {
                        matched = DirectionalStitchMatch {
                            overlap: head_up.overlap,
                            appended_height: head_up.appended_height,
                            score: head_up.score,
                            confident: true,
                            direction: StitchDirection::Up,
                        };
                        base_top = self.captured_top;
                        reference_rgba = Some(head_rgba);
                    }
                }
            }
        }

        if !matched.confident || matched.appended_height <= 2 {
            return StitchOutcome::NoMatch;
        }

        let movement = matched.appended_height;
        let next_top = match matched.direction {
            StitchDirection::Down => base_top + movement as i64,
            StitchDirection::Up => base_top - movement as i64,
        };
        let next_bottom = next_top + fh as i64;

        let prepend_height = (self.captured_top - next_top).clamp(0, fh as i64) as usize;
        let append_height = (next_bottom - self.captured_bottom).clamp(0, fh as i64) as usize;

        let row_bytes = w * 4;

        if append_height > 0 {
            let add = append_height.min((MAX_STITCH_HEIGHT - self.height) as usize);
            if add == 0 {
                return StitchOutcome::LimitReached;
            }
            let seam_in_next = reference_rgba
                .as_deref()
                .and_then(|ref_buf| {
                    find_content_seam_row(
                        &next.rgba,
                        ref_buf,
                        w,
                        fh,
                        add,
                        movement,
                        StitchDirection::Down,
                    )
                })
                .unwrap_or(fh - add);

            // Rows from `seam_in_next .. fh` of `next` replace the overlapping bottom slice
            // plus append `add` brand-new rows (cleanly removing old sticky footers).
            let replace_rows = (fh - seam_in_next).saturating_sub(add);
            let keep_rows = (self.height as usize).saturating_sub(replace_rows);
            self.rgba.truncate(keep_rows * row_bytes);
            self.rgba.extend_from_slice(&next.rgba[seam_in_next * row_bytes..]);

            self.captured_bottom += add as i64;
            self.height = (self.captured_bottom - self.captured_top) as u32;
            self.frame_count += 1;
            self.record_viewport(next_top, next);
            return StitchOutcome::Appended {
                added_rows: add as u32,
            };
        }

        if prepend_height > 0 {
            let add = prepend_height.min((MAX_STITCH_HEIGHT - self.height) as usize);
            if add == 0 {
                return StitchOutcome::LimitReached;
            }
            let seam_in_next = reference_rgba
                .as_deref()
                .and_then(|ref_buf| {
                    find_content_seam_row(
                        &next.rgba,
                        ref_buf,
                        w,
                        fh,
                        add,
                        movement,
                        StitchDirection::Up,
                    )
                })
                .unwrap_or(add);

            // Rows `0 .. seam_in_next` of `next` prepend `add` brand-new rows and cleanly
            // overwrite `seam_in_next - add` overlapping top rows (removing old sticky headers).
            let replace_rows = seam_in_next.saturating_sub(add);
            let skip_existing = replace_rows.min(self.height as usize);
            let new_total_rows = self.height as usize + add;
            let mut combined = Vec::with_capacity(new_total_rows * row_bytes);
            combined.extend_from_slice(&next.rgba[..seam_in_next * row_bytes]);
            combined.extend_from_slice(&self.rgba[skip_existing * row_bytes..]);
            self.rgba = combined;

            self.captured_top -= add as i64;
            self.height = (self.captured_bottom - self.captured_top) as u32;
            self.frame_count += 1;
            self.record_viewport(next_top, next);
            return StitchOutcome::Prepended {
                added_rows: add as u32,
            };
        }

        // Scrolled within already-captured vertical range: update current viewport without duplicating.
        self.record_viewport(next_top, next);
        StitchOutcome::Revisited
    }

    fn record_viewport(&mut self, top: i64, mut frame: PreparedFrame) {
        self.current_top = top;
        let sig = frame.to_signature();
        self.current_frame = frame;
        if let Some(pos) = self.visited_viewports.iter().position(|(t, _)| *t == top) {
            self.visited_viewports[pos] = (top, sig);
        } else {
            if self.visited_viewports.len() >= MAX_VISITED_VIEWPORTS {
                self.visited_viewports.remove(0);
            }
            self.visited_viewports.push((top, sig));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthesizes a tall rich document image (white page with dark text-like stripes,
    /// varied colored accents per line, optional fixed sticky header/footer & right scrollbar).
    fn make_document(width: usize, total_height: usize) -> Vec<u8> {
        let mut buf = vec![248u8; width * total_height * 4];
        for y in 0..total_height {
            let line_idx = y / 22;
            let in_line = y % 22;
            let is_text_row = (4..14).contains(&in_line);
            let row_off = y * width * 4;
            for x in 0..width {
                let off = row_off + x * 4;
                buf[off + 3] = 255;
                if is_text_row && x >= 32 && x < width - 48 {
                    // Pseudo-random per-line word pattern so every line has a unique signature.
                    let hash = (line_idx
                        .wrapping_mul(2654435761)
                        .wrapping_add((x / 7).wrapping_mul(2246822519))
                        .wrapping_add(in_line.wrapping_mul(3266489917)))
                        % 17;
                    if hash < 5 {
                        buf[off] = ((line_idx * 37) % 120) as u8;
                        buf[off + 1] = ((line_idx * 53) % 90) as u8;
                        buf[off + 2] = ((line_idx * 71) % 140) as u8;
                    }
                }
            }
        }
        buf
    }

    fn slice_viewport(
        doc: &[u8],
        width: usize,
        top: usize,
        view_h: usize,
        sticky_header: usize,
        sticky_footer: usize,
        scrollbar_thumb_y: Option<usize>,
    ) -> Vec<u8> {
        let mut frame = vec![0u8; width * view_h * 4];
        let row_bytes = width * 4;
        frame.copy_from_slice(&doc[top * row_bytes..(top + view_h) * row_bytes]);

        // Paint fixed sticky header
        for y in 0..sticky_header.min(view_h) {
            for x in 0..width {
                let off = (y * width + x) * 4;
                frame[off] = 32;
                frame[off + 1] = 36;
                frame[off + 2] = 48;
                frame[off + 3] = 255;
            }
        }
        // Paint fixed sticky footer
        for y in view_h.saturating_sub(sticky_footer)..view_h {
            for x in 0..width {
                let off = (y * width + x) * 4;
                frame[off] = 40;
                frame[off + 1] = 42;
                frame[off + 2] = 56;
                frame[off + 3] = 255;
            }
        }
        // Paint moving scrollbar on the far right (within 6% side margin)
        if let Some(ty) = scrollbar_thumb_y {
            let sb_w = (width / 25).max(8);
            for y in 0..view_h {
                let is_thumb = y >= ty && y < ty + 40;
                let v = if is_thumb { 110 } else { 220 };
                for x in (width - sb_w)..width {
                    let off = (y * width + x) * 4;
                    frame[off] = v;
                    frame[off + 1] = v;
                    frame[off + 2] = v;
                    frame[off + 3] = 255;
                }
            }
        }
        frame
    }

    #[test]
    fn stitches_downward_non_multiple_shifts_and_small_ticks() {
        let w = 420;
        let vh = 320;
        let doc = make_document(w, 1200);
        let f0 = slice_viewport(&doc, w, 0, vh, 0, 0, Some(10));
        let mut buf = StitchBuffer::new(w as u32, vh as u32, f0);

        // Non-multiple-of-3 shift (100px) — previously failed in naive coarse step-3 matcher!
        let f1 = slice_viewport(&doc, w, 100, vh, 0, 0, Some(50));
        assert_eq!(
            buf.merge_frame(&f1, vh as u32),
            StitchOutcome::Appended { added_rows: 100 }
        );
        assert_eq!(buf.height, 420);

        // Tiny 7px manual wheel nudge
        let f2 = slice_viewport(&doc, w, 107, vh, 0, 0, Some(54));
        assert_eq!(
            buf.merge_frame(&f2, vh as u32),
            StitchOutcome::Appended { added_rows: 7 }
        );
        assert_eq!(buf.height, 427);

        // Large 70% scroll jump (224px)
        let f3 = slice_viewport(&doc, w, 331, vh, 0, 0, Some(140));
        assert_eq!(
            buf.merge_frame(&f3, vh as u32),
            StitchOutcome::Appended { added_rows: 224 }
        );
        assert_eq!(buf.height, 651);
    }

    #[test]
    fn stitches_upward_and_bidirectional_without_duplicating_revisits() {
        let w = 420;
        let vh = 320;
        let doc = make_document(w, 1200);

        // Start in the middle of the document (y = 400)
        let f0 = slice_viewport(&doc, w, 400, vh, 24, 24, Some(100));
        let mut buf = StitchBuffer::new(w as u32, vh as u32, f0);

        // Scroll UP by 115px -> should prepend 115 rows cleanly
        let f_up = slice_viewport(&doc, w, 285, vh, 24, 24, Some(70));
        assert_eq!(
            buf.merge_frame(&f_up, vh as u32),
            StitchOutcome::Prepended { added_rows: 115 }
        );
        assert_eq!(buf.height, 435);

        // Scroll back DOWN by 115px (returning to starting viewport) -> Revisited, no growth!
        let f_back = slice_viewport(&doc, w, 400, vh, 24, 24, Some(100));
        assert_eq!(buf.merge_frame(&f_back, vh as u32), StitchOutcome::Revisited);
        assert_eq!(buf.height, 435);

        // Keep scrolling DOWN past the original bottom by 140px -> Appended 140 rows!
        let f_down = slice_viewport(&doc, w, 540, vh, 24, 24, Some(150));
        assert_eq!(
            buf.merge_frame(&f_down, vh as u32),
            StitchOutcome::Appended { added_rows: 140 }
        );
        assert_eq!(buf.height, 575);
    }

    #[test]
    fn rejects_duplicate_frames() {
        let w = 360;
        let vh = 280;
        let doc = make_document(w, 600);
        let f0 = slice_viewport(&doc, w, 0, vh, 0, 0, None);
        let mut buf = StitchBuffer::new(w as u32, vh as u32, f0.clone());
        assert_eq!(buf.merge_frame(&f0, vh as u32), StitchOutcome::Duplicate);
        assert_eq!(buf.height, vh as u32);
    }
}
