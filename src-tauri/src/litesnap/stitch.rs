/// Fast bidirectional vertical image stitcher for long screenshots.
/// All pixel buffers are top-down RGBA (4 bytes per pixel).

pub const MAX_STITCH_HEIGHT: u32 = 24_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchOutcome {
    Appended { added_rows: u32 },
    Prepended { added_rows: u32 },
    Duplicate,
    NoMatch,
    LimitReached,
}

pub struct StitchBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub frame_count: u32,
}

impl StitchBuffer {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba,
            frame_count: 1,
        }
    }

    pub fn merge_frame(&mut self, frame_rgba: &[u8], frame_h: u32) -> StitchOutcome {
        let w = self.width as usize;
        let fh = frame_h as usize;
        let sh = self.height as usize;
        if w < 16 || fh < 32 || frame_rgba.len() != w * fh * 4 {
            return StitchOutcome::NoMatch;
        }
        if self.height >= MAX_STITCH_HEIGHT {
            return StitchOutcome::LimitReached;
        }

        // Guard margins skip fixed top headers / bottom footers when matching overlap.
        let guard = (fh / 10).clamp(8, 44);
        let core_top = guard;
        let core_bottom = fh.saturating_sub(guard);
        let core_h = core_bottom.saturating_sub(core_top);
        if core_h < 24 {
            return StitchOutcome::NoMatch;
        }

        // Check if identical to the latest bottom slice (or top slice).
        if sh >= fh {
            let tail_y = sh - fh;
            if band_mad(&self.rgba, tail_y + core_top, frame_rgba, core_top, w, core_h) < 2.2 {
                return StitchOutcome::Duplicate;
            }
            if band_mad(&self.rgba, core_top, frame_rgba, core_top, w, core_h) < 2.2 {
                return StitchOutcome::Duplicate;
            }
        }

        // 1. Try downward scroll (append new bottom rows).
        if let Some(shift) = find_downward_shift(&self.rgba, sh, frame_rgba, fh, w, guard) {
            let add = shift.min((MAX_STITCH_HEIGHT - self.height) as usize);
            if add == 0 {
                return StitchOutcome::LimitReached;
            }
            // Replace bottom guard strip cleanly when blending so fixed footer doesn't ghost.
            let src_start = fh - add;
            let row_bytes = w * 4;
            if guard > 0 && sh > guard && src_start >= guard {
                let overwrite_rows = guard.min(sh).min(src_start);
                let dst_off = (sh - overwrite_rows) * row_bytes;
                let src_off = (src_start - overwrite_rows) * row_bytes;
                self.rgba[dst_off..dst_off + overwrite_rows * row_bytes]
                    .copy_from_slice(&frame_rgba[src_off..src_off + overwrite_rows * row_bytes]);
            }
            self.rgba.extend_from_slice(&frame_rgba[src_start * row_bytes..]);
            self.height += add as u32;
            self.frame_count += 1;
            return StitchOutcome::Appended {
                added_rows: add as u32,
            };
        }

        // 2. Try upward scroll (prepend new top rows).
        if let Some(shift) = find_upward_shift(&self.rgba, sh, frame_rgba, fh, w, guard) {
            let add = shift.min((MAX_STITCH_HEIGHT - self.height) as usize);
            if add == 0 {
                return StitchOutcome::LimitReached;
            }
            let row_bytes = w * 4;
            let mut next = Vec::with_capacity((sh + add) * row_bytes);
            next.extend_from_slice(&frame_rgba[..add * row_bytes]);
            next.extend_from_slice(&self.rgba);
            self.rgba = next;
            self.height += add as u32;
            self.frame_count += 1;
            return StitchOutcome::Prepended {
                added_rows: add as u32,
            };
        }

        StitchOutcome::NoMatch
    }
}

fn row_luma_variance(buf: &[u8], y0: usize, w: usize, rows: usize) -> f32 {
    let x_step = (w / 48).max(1);
    let y_step = (rows / 16).max(1);
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut count = 0usize;
    let mut y = y0;
    while y < y0 + rows {
        let row_off = y * w * 4;
        let mut x = 0;
        while x < w {
            let idx = row_off + x * 4;
            let luma = 0.299 * buf[idx] as f64
                + 0.587 * buf[idx + 1] as f64
                + 0.114 * buf[idx + 2] as f64;
            sum += luma;
            sum_sq += luma * luma;
            count += 1;
            x += x_step;
        }
        y += y_step;
    }
    if count == 0 {
        return 0.0;
    }
    let mean = sum / count as f64;
    ((sum_sq / count as f64) - mean * mean).max(0.0).sqrt() as f32
}

fn band_mad(a: &[u8], ay0: usize, b: &[u8], by0: usize, w: usize, rows: usize) -> f32 {
    let x_step = (w / 64).max(1);
    let y_step = (rows / 24).max(1);
    let mut total = 0u64;
    let mut samples = 0u64;
    let mut dy = 0usize;
    while dy < rows {
        let a_row = (ay0 + dy) * w * 4;
        let b_row = (by0 + dy) * w * 4;
        let mut x = 0usize;
        while x < w {
            let ai = a_row + x * 4;
            let bi = b_row + x * 4;
            total += a[ai].abs_diff(b[bi]) as u64
                + a[ai + 1].abs_diff(b[bi + 1]) as u64
                + a[ai + 2].abs_diff(b[bi + 2]) as u64;
            samples += 3;
            x += x_step;
        }
        dy += y_step;
    }
    if samples == 0 {
        255.0
    } else {
        total as f32 / samples as f32
    }
}

/// Downward scroll: frame moved up by `shift` rows relative to the tail of `stitched`.
/// Therefore stitched[sh - fh + shift .. sh - guard] aligns with frame[0 .. fh - shift - guard].
fn find_downward_shift(
    stitched: &[u8],
    sh: usize,
    frame: &[u8],
    fh: usize,
    w: usize,
    guard: usize,
) -> Option<usize> {
    if sh < fh {
        return None;
    }
    let min_shift = 8usize;
    let min_overlap = (fh / 4).clamp(24, 120);
    let max_shift = fh.saturating_sub(guard * 2 + min_overlap);
    if max_shift <= min_shift {
        return None;
    }

    let tail_base = sh - fh;
    // Reject nearly solid-color overlap bands that could cause spurious stitches.
    let mut best_shift = None;
    let mut best_mad = 11.5f32;

    // Coarse search (step 3) then fine refine around the winner.
    let mut s = min_shift;
    while s <= max_shift {
        let ay0 = tail_base + guard + s;
        let by0 = guard;
        let overlap = fh - guard * 2 - s;
        let mad = band_mad(stitched, ay0, frame, by0, w, overlap);
        if mad < best_mad {
            best_mad = mad;
            best_shift = Some(s);
        }
        s += 3;
    }

    let coarse = best_shift?;
    let mut fine_shift = coarse;
    let mut fine_mad = best_mad;
    let lo = coarse.saturating_sub(3).max(min_shift);
    let hi = (coarse + 3).min(max_shift);
    for cand in lo..=hi {
        let ay0 = tail_base + guard + cand;
        let by0 = guard;
        let overlap = fh - guard * 2 - cand;
        let mad = band_mad(stitched, ay0, frame, by0, w, overlap);
        if mad < fine_mad {
            fine_mad = mad;
            fine_shift = cand;
        }
    }

    let overlap = fh - guard * 2 - fine_shift;
    if row_luma_variance(frame, guard, w, overlap) < 2.5 {
        return None;
    }
    if fine_mad < 10.5 {
        Some(fine_shift)
    } else {
        None
    }
}

/// Upward scroll: frame moved down by `shift` rows relative to the top of `stitched`.
/// Therefore stitched[guard .. fh - shift - guard] aligns with frame[guard + shift .. fh - guard].
fn find_upward_shift(
    stitched: &[u8],
    sh: usize,
    frame: &[u8],
    fh: usize,
    w: usize,
    guard: usize,
) -> Option<usize> {
    if sh < fh {
        return None;
    }
    let min_shift = 8usize;
    let min_overlap = (fh / 4).clamp(24, 120);
    let max_shift = fh.saturating_sub(guard * 2 + min_overlap);
    if max_shift <= min_shift {
        return None;
    }

    let mut best_shift = None;
    let mut best_mad = 11.5f32;
    let mut s = min_shift;
    while s <= max_shift {
        let ay0 = guard;
        let by0 = guard + s;
        let overlap = fh - guard * 2 - s;
        let mad = band_mad(stitched, ay0, frame, by0, w, overlap);
        if mad < best_mad {
            best_mad = mad;
            best_shift = Some(s);
        }
        s += 3;
    }

    let coarse = best_shift?;
    let mut fine_shift = coarse;
    let mut fine_mad = best_mad;
    let lo = coarse.saturating_sub(3).max(min_shift);
    let hi = (coarse + 3).min(max_shift);
    for cand in lo..=hi {
        let ay0 = guard;
        let by0 = guard + cand;
        let overlap = fh - guard * 2 - cand;
        let mad = band_mad(stitched, ay0, frame, by0, w, overlap);
        if mad < fine_mad {
            fine_mad = mad;
            fine_shift = cand;
        }
    }

    let overlap = fh - guard * 2 - fine_shift;
    if row_luma_variance(frame, guard + fine_shift, w, overlap) < 2.5 {
        return None;
    }
    if fine_mad < 10.5 {
        Some(fine_shift)
    } else {
        None
    }
}
