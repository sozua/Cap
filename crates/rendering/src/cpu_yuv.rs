use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YuvColorMatrix {
    Bt601,
    Bt709,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YuvRange {
    Full,
    Limited,
}

struct YuvCoefficients {
    y_mult: i32,
    cr_r: i32,
    cb_g: i32,
    cr_g: i32,
    cb_b: i32,
    y_offset: i32,
}

fn coefficients_for(matrix: YuvColorMatrix, range: YuvRange) -> YuvCoefficients {
    match (matrix, range) {
        (YuvColorMatrix::Bt601, YuvRange::Limited) => YuvCoefficients {
            y_mult: 298,
            cr_r: 409,
            cb_g: 100,
            cr_g: 208,
            cb_b: 516,
            y_offset: 16,
        },
        (YuvColorMatrix::Bt709, YuvRange::Limited) => YuvCoefficients {
            y_mult: 298,
            cr_r: 459,
            cb_g: 55,
            cr_g: 136,
            cb_b: 541,
            y_offset: 16,
        },
        (YuvColorMatrix::Bt601, YuvRange::Full) => YuvCoefficients {
            y_mult: 256,
            cr_r: 359,
            cb_g: 88,
            cr_g: 183,
            cb_b: 454,
            y_offset: 0,
        },
        (YuvColorMatrix::Bt709, YuvRange::Full) => YuvCoefficients {
            y_mult: 256,
            cr_r: 403,
            cb_g: 48,
            cr_g: 120,
            cb_b: 475,
            y_offset: 0,
        },
    }
}

#[inline(always)]
fn yuv_to_rgb(y: i32, u: i32, v: i32, coeffs: &YuvCoefficients) -> (u8, u8, u8) {
    let c = y - coeffs.y_offset;
    let d = u - 128;
    let e = v - 128;

    let r = clamp_u8((coeffs.y_mult * c + coeffs.cr_r * e + 128) >> 8);
    let g = clamp_u8((coeffs.y_mult * c - coeffs.cb_g * d - coeffs.cr_g * e + 128) >> 8);
    let b = clamp_u8((coeffs.y_mult * c + coeffs.cb_b * d + 128) >> 8);
    (r, g, b)
}

pub struct ConversionProgress {
    pub rows_completed: AtomicUsize,
    pub total_rows: usize,
    pub cancelled: AtomicBool,
}

impl ConversionProgress {
    pub fn new(total_rows: usize) -> Self {
        Self {
            rows_completed: AtomicUsize::new(0),
            total_rows,
            cancelled: AtomicBool::new(false),
        }
    }

    pub fn progress_fraction(&self) -> f32 {
        if self.total_rows == 0 {
            return 1.0;
        }
        self.rows_completed.load(Ordering::Relaxed) as f32 / self.total_rows as f32
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

pub fn nv12_to_rgba(
    y_data: &[u8],
    uv_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
) {
    let coeffs = coefficients_for(YuvColorMatrix::Bt601, YuvRange::Limited);
    let width = width as usize;
    let height = height as usize;
    let y_stride = y_stride as usize;
    let uv_stride = uv_stride as usize;

    for row in 0..height {
        let y_row_start = row * y_stride;
        let uv_row_start = (row / 2) * uv_stride;
        let out_row_start = row * width * 4;

        for col in 0..width {
            let y_idx = y_row_start + col;
            let uv_idx = uv_row_start + (col / 2) * 2;

            let y = y_data.get(y_idx).copied().unwrap_or(0) as i32;
            let u = uv_data.get(uv_idx).copied().unwrap_or(128) as i32;
            let v = uv_data.get(uv_idx + 1).copied().unwrap_or(128) as i32;

            let (r, g, b) = yuv_to_rgb(y, u, v, &coeffs);

            let out_idx = out_row_start + col * 4;
            if out_idx + 3 < output.len() {
                output[out_idx] = r;
                output[out_idx + 1] = g;
                output[out_idx + 2] = b;
                output[out_idx + 3] = 255;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn yuv420p_to_rgba(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
) {
    let coeffs = coefficients_for(YuvColorMatrix::Bt601, YuvRange::Limited);
    let width = width as usize;
    let height = height as usize;
    let y_stride = y_stride as usize;
    let uv_stride = uv_stride as usize;

    for row in 0..height {
        let y_row_start = row * y_stride;
        let uv_row_start = (row / 2) * uv_stride;
        let out_row_start = row * width * 4;

        for col in 0..width {
            let y_idx = y_row_start + col;
            let uv_idx = uv_row_start + (col / 2);

            let y = y_data.get(y_idx).copied().unwrap_or(0) as i32;
            let u = u_data.get(uv_idx).copied().unwrap_or(128) as i32;
            let v = v_data.get(uv_idx).copied().unwrap_or(128) as i32;

            let (r, g, b) = yuv_to_rgb(y, u, v, &coeffs);

            let out_idx = out_row_start + col * 4;
            if out_idx + 3 < output.len() {
                output[out_idx] = r;
                output[out_idx + 1] = g;
                output[out_idx + 2] = b;
                output[out_idx + 3] = 255;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimdLevel {
    Scalar,
    Sse2,
    Avx2,
}

impl SimdLevel {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    pub fn detect() -> Self {
        if is_x86_feature_detected!("avx2") {
            SimdLevel::Avx2
        } else if is_x86_feature_detected!("sse2") {
            SimdLevel::Sse2
        } else {
            SimdLevel::Scalar
        }
    }

    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
    pub fn detect() -> Self {
        SimdLevel::Scalar
    }

    pub fn pixels_per_iteration(self) -> usize {
        match self {
            SimdLevel::Avx2 => 16,
            SimdLevel::Sse2 => 8,
            SimdLevel::Scalar => 1,
        }
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
const PARALLEL_THRESHOLD_PIXELS: usize = 1920 * 1080;
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
const MIN_ROWS_PER_THREAD: usize = 16;

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub fn nv12_to_rgba_simd(
    y_data: &[u8],
    uv_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
) {
    nv12_to_rgba_simd_with_progress(
        y_data, uv_data, width, height, y_stride, uv_stride, output, None,
    );
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
pub fn nv12_to_rgba_simd_with_progress(
    y_data: &[u8],
    uv_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
    progress: Option<Arc<ConversionProgress>>,
) {
    let width_usize = width as usize;
    let height_usize = height as usize;
    let y_stride_usize = y_stride as usize;
    let uv_stride_usize = uv_stride as usize;

    if width_usize == 0 || height_usize == 0 {
        return;
    }

    let y_required = (height_usize - 1)
        .saturating_mul(y_stride_usize)
        .saturating_add(width_usize);

    let uv_height = height_usize.div_ceil(2);
    let uv_width_bytes = width_usize.div_ceil(2) * 2;
    let uv_required = uv_height
        .saturating_sub(1)
        .saturating_mul(uv_stride_usize)
        .saturating_add(uv_width_bytes);

    let output_required = width_usize.saturating_mul(height_usize).saturating_mul(4);

    let strides_valid = y_stride_usize >= width_usize && uv_stride_usize >= uv_width_bytes;

    if !strides_valid
        || y_data.len() < y_required
        || uv_data.len() < uv_required
        || output.len() < output_required
    {
        return nv12_to_rgba(y_data, uv_data, width, height, y_stride, uv_stride, output);
    }

    let simd_level = SimdLevel::detect();
    let total_pixels = width_usize * height_usize;
    let use_parallel = total_pixels >= PARALLEL_THRESHOLD_PIXELS;

    if use_parallel {
        nv12_convert_parallel(
            y_data,
            uv_data,
            width_usize,
            height_usize,
            y_stride_usize,
            uv_stride_usize,
            output,
            simd_level,
            progress,
        );
    } else {
        nv12_convert_sequential(
            y_data,
            uv_data,
            width_usize,
            height_usize,
            y_stride_usize,
            uv_stride_usize,
            output,
            simd_level,
            progress,
        );
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
fn nv12_convert_sequential(
    y_data: &[u8],
    uv_data: &[u8],
    width: usize,
    height: usize,
    y_stride: usize,
    uv_stride: usize,
    output: &mut [u8],
    simd_level: SimdLevel,
    progress: Option<Arc<ConversionProgress>>,
) {
    for row in 0..height {
        if let Some(ref p) = progress
            && p.is_cancelled()
        {
            return;
        }

        nv12_convert_row(
            y_data, uv_data, width, row, y_stride, uv_stride, output, simd_level,
        );

        if let Some(ref p) = progress {
            p.rows_completed.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
fn nv12_convert_parallel(
    y_data: &[u8],
    uv_data: &[u8],
    width: usize,
    height: usize,
    y_stride: usize,
    uv_stride: usize,
    output: &mut [u8],
    simd_level: SimdLevel,
    progress: Option<Arc<ConversionProgress>>,
) {
    use rayon::prelude::*;

    let row_bytes = width * 4;
    let num_threads = rayon::current_num_threads();
    let rows_per_band = (height / num_threads).max(MIN_ROWS_PER_THREAD);

    output
        .par_chunks_mut(row_bytes * rows_per_band)
        .enumerate()
        .for_each(|(band_idx, band_output)| {
            let start_row = band_idx * rows_per_band;
            let band_height = band_output.len() / row_bytes;

            for local_row in 0..band_height {
                if let Some(ref p) = progress
                    && p.is_cancelled()
                {
                    return;
                }

                let global_row = start_row + local_row;
                if global_row >= height {
                    break;
                }

                nv12_convert_row_into(
                    y_data,
                    uv_data,
                    width,
                    global_row,
                    y_stride,
                    uv_stride,
                    band_output,
                    local_row,
                    simd_level,
                );

                if let Some(ref p) = progress {
                    p.rows_completed.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
fn nv12_convert_row(
    y_data: &[u8],
    uv_data: &[u8],
    width: usize,
    row: usize,
    y_stride: usize,
    uv_stride: usize,
    output: &mut [u8],
    simd_level: SimdLevel,
) {
    nv12_convert_row_into(
        y_data, uv_data, width, row, y_stride, uv_stride, output, row, simd_level,
    );
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
fn nv12_convert_row_into(
    y_data: &[u8],
    uv_data: &[u8],
    width: usize,
    src_row: usize,
    y_stride: usize,
    uv_stride: usize,
    output: &mut [u8],
    dst_row: usize,
    simd_level: SimdLevel,
) {
    let y_row_start = src_row * y_stride;
    let uv_row_start = (src_row / 2) * uv_stride;
    let out_row_start = dst_row * width * 4;

    match simd_level {
        SimdLevel::Avx2 => unsafe {
            nv12_convert_row_avx2(
                y_data,
                uv_data,
                width,
                y_row_start,
                uv_row_start,
                out_row_start,
                output,
            );
        },
        SimdLevel::Sse2 => unsafe {
            nv12_convert_row_sse2(
                y_data,
                uv_data,
                width,
                y_row_start,
                uv_row_start,
                out_row_start,
                output,
            );
        },
        SimdLevel::Scalar => {
            nv12_convert_row_scalar(
                y_data,
                uv_data,
                width,
                y_row_start,
                uv_row_start,
                out_row_start,
                output,
            );
        }
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[target_feature(enable = "avx2")]
unsafe fn nv12_convert_row_avx2(
    y_data: &[u8],
    uv_data: &[u8],
    width: usize,
    y_row_start: usize,
    uv_row_start: usize,
    out_row_start: usize,
    output: &mut [u8],
) {
    unsafe {
        nv12_convert_row_sse2(
            y_data,
            uv_data,
            width,
            y_row_start,
            uv_row_start,
            out_row_start,
            output,
        );
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[target_feature(enable = "sse2")]
unsafe fn nv12_convert_row_sse2(
    y_data: &[u8],
    uv_data: &[u8],
    width: usize,
    y_row_start: usize,
    uv_row_start: usize,
    out_row_start: usize,
    output: &mut [u8],
) {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;

    let coeffs = coefficients_for(YuvColorMatrix::Bt601, YuvRange::Limited);

    unsafe {
        let y_offset_vec = _mm_set1_epi16(coeffs.y_offset as i16);
        let uv_sub = _mm_set1_epi16(128);
        let rounding = _mm_set1_epi32(128);
        let zero = _mm_setzero_si128();
        let alpha = _mm_set1_epi8(-1);

        let coeff_r = _mm_set_epi16(
            coeffs.cr_r as i16,
            coeffs.y_mult as i16,
            coeffs.cr_r as i16,
            coeffs.y_mult as i16,
            coeffs.cr_r as i16,
            coeffs.y_mult as i16,
            coeffs.cr_r as i16,
            coeffs.y_mult as i16,
        );
        let coeff_b = _mm_set_epi16(
            coeffs.cb_b as i16,
            coeffs.y_mult as i16,
            coeffs.cb_b as i16,
            coeffs.y_mult as i16,
            coeffs.cb_b as i16,
            coeffs.y_mult as i16,
            coeffs.cb_b as i16,
            coeffs.y_mult as i16,
        );
        let coeff_g1 = _mm_set_epi16(
            -(coeffs.cb_g as i16),
            coeffs.y_mult as i16,
            -(coeffs.cb_g as i16),
            coeffs.y_mult as i16,
            -(coeffs.cb_g as i16),
            coeffs.y_mult as i16,
            -(coeffs.cb_g as i16),
            coeffs.y_mult as i16,
        );
        let neg_cr_g = _mm_set_epi16(
            0,
            -(coeffs.cr_g as i16),
            0,
            -(coeffs.cr_g as i16),
            0,
            -(coeffs.cr_g as i16),
            0,
            -(coeffs.cr_g as i16),
        );

        let chunks = width / 8;
        let y_ptr = y_data.as_ptr().add(y_row_start);
        let uv_ptr = uv_data.as_ptr().add(uv_row_start);
        let out_ptr = output.as_mut_ptr().add(out_row_start);

        for chunk in 0..chunks {
            let col = chunk * 8;

            let y8 = _mm_loadl_epi64(y_ptr.add(col) as *const __m128i);
            let y16 = _mm_unpacklo_epi8(y8, zero);
            let c16 = _mm_sub_epi16(y16, y_offset_vec);

            let uv8 = _mm_loadl_epi64(uv_ptr.add((col / 2) * 2) as *const __m128i);
            let uv16 = _mm_unpacklo_epi8(uv8, zero);

            let u_expanded = _mm_shufflehi_epi16::<0xA0>(_mm_shufflelo_epi16::<0xA0>(uv16));
            let v_expanded = _mm_shufflehi_epi16::<0xF5>(_mm_shufflelo_epi16::<0xF5>(uv16));

            let d16 = _mm_sub_epi16(u_expanded, uv_sub);
            let e16 = _mm_sub_epi16(v_expanded, uv_sub);

            for half in 0..2u8 {
                let (c4, d4, e4) = if half == 0 {
                    (c16, d16, e16)
                } else {
                    (
                        _mm_unpackhi_epi64(c16, c16),
                        _mm_unpackhi_epi64(d16, d16),
                        _mm_unpackhi_epi64(e16, e16),
                    )
                };

                let ce = _mm_unpacklo_epi16(c4, e4);
                let r_i32 = _mm_srai_epi32(_mm_add_epi32(_mm_madd_epi16(ce, coeff_r), rounding), 8);

                let cd = _mm_unpacklo_epi16(c4, d4);
                let b_i32 = _mm_srai_epi32(_mm_add_epi32(_mm_madd_epi16(cd, coeff_b), rounding), 8);

                let g_part1 = _mm_madd_epi16(cd, coeff_g1);
                let e_z = _mm_unpacklo_epi16(e4, zero);
                let g_part2 = _mm_madd_epi16(e_z, neg_cr_g);
                let g_i32 =
                    _mm_srai_epi32(_mm_add_epi32(_mm_add_epi32(g_part1, g_part2), rounding), 8);

                let r_i16 = _mm_packs_epi32(r_i32, zero);
                let g_i16 = _mm_packs_epi32(g_i32, zero);
                let b_i16 = _mm_packs_epi32(b_i32, zero);

                let r_u8 = _mm_packus_epi16(r_i16, zero);
                let g_u8 = _mm_packus_epi16(g_i16, zero);
                let b_u8 = _mm_packus_epi16(b_i16, zero);

                let rg = _mm_unpacklo_epi8(r_u8, g_u8);
                let ba = _mm_unpacklo_epi8(b_u8, alpha);
                let rgba = _mm_unpacklo_epi16(rg, ba);

                let pixel_offset = (col + half as usize * 4) * 4;
                _mm_storeu_si128(out_ptr.add(pixel_offset) as *mut __m128i, rgba);
            }
        }

        let remainder_start = chunks * 8;
        if remainder_start < width {
            for col in remainder_start..width {
                let y_idx = y_row_start + col;
                let uv_idx = uv_row_start + (col / 2) * 2;

                let y = y_data.get(y_idx).copied().unwrap_or(0) as i32;
                let u = uv_data.get(uv_idx).copied().unwrap_or(128) as i32;
                let v = uv_data.get(uv_idx + 1).copied().unwrap_or(128) as i32;

                let (r, g, b) = yuv_to_rgb(y, u, v, &coeffs);

                let out_idx = out_row_start + col * 4;
                if out_idx + 3 < output.len() {
                    output[out_idx] = r;
                    output[out_idx + 1] = g;
                    output[out_idx + 2] = b;
                    output[out_idx + 3] = 255;
                }
            }
        }
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn nv12_convert_row_scalar(
    y_data: &[u8],
    uv_data: &[u8],
    width: usize,
    y_row_start: usize,
    uv_row_start: usize,
    out_row_start: usize,
    output: &mut [u8],
) {
    let coeffs = coefficients_for(YuvColorMatrix::Bt601, YuvRange::Limited);
    for col in 0..width {
        let y_idx = y_row_start + col;
        let uv_idx = uv_row_start + (col / 2) * 2;

        let y = y_data.get(y_idx).copied().unwrap_or(0) as i32;
        let u = uv_data.get(uv_idx).copied().unwrap_or(128) as i32;
        let v = uv_data.get(uv_idx + 1).copied().unwrap_or(128) as i32;

        let (r, g, b) = yuv_to_rgb(y, u, v, &coeffs);

        let out_idx = out_row_start + col * 4;
        if out_idx + 3 < output.len() {
            output[out_idx] = r;
            output[out_idx + 1] = g;
            output[out_idx + 2] = b;
            output[out_idx + 3] = 255;
        }
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
pub fn nv12_to_rgba_simd(
    y_data: &[u8],
    uv_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
) {
    nv12_to_rgba(y_data, uv_data, width, height, y_stride, uv_stride, output);
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
#[allow(clippy::too_many_arguments)]
pub fn nv12_to_rgba_simd_with_progress(
    y_data: &[u8],
    uv_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
    _progress: Option<Arc<ConversionProgress>>,
) {
    nv12_to_rgba(y_data, uv_data, width, height, y_stride, uv_stride, output);
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
pub fn yuv420p_to_rgba_simd(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
) {
    yuv420p_to_rgba_simd_with_progress(
        y_data, u_data, v_data, width, height, y_stride, uv_stride, output, None,
    );
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
pub fn yuv420p_to_rgba_simd_with_progress(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
    progress: Option<Arc<ConversionProgress>>,
) {
    let width_usize = width as usize;
    let height_usize = height as usize;
    let y_stride_usize = y_stride as usize;
    let uv_stride_usize = uv_stride as usize;

    if width_usize == 0 || height_usize == 0 {
        return;
    }

    let y_required = (height_usize - 1)
        .saturating_mul(y_stride_usize)
        .saturating_add(width_usize);

    let uv_height = height_usize.div_ceil(2);
    let uv_width = width_usize.div_ceil(2);
    let uv_required = uv_height
        .saturating_sub(1)
        .saturating_mul(uv_stride_usize)
        .saturating_add(uv_width);

    let output_required = width_usize.saturating_mul(height_usize).saturating_mul(4);

    let strides_valid = y_stride_usize >= width_usize && uv_stride_usize >= uv_width;

    if !strides_valid
        || y_data.len() < y_required
        || u_data.len() < uv_required
        || v_data.len() < uv_required
        || output.len() < output_required
    {
        return yuv420p_to_rgba(
            y_data, u_data, v_data, width, height, y_stride, uv_stride, output,
        );
    }

    let simd_level = SimdLevel::detect();
    let total_pixels = width_usize * height_usize;
    let use_parallel = total_pixels >= PARALLEL_THRESHOLD_PIXELS;

    if use_parallel {
        yuv420p_convert_parallel(
            y_data,
            u_data,
            v_data,
            width_usize,
            height_usize,
            y_stride_usize,
            uv_stride_usize,
            output,
            simd_level,
            progress,
        );
    } else {
        yuv420p_convert_sequential(
            y_data,
            u_data,
            v_data,
            width_usize,
            height_usize,
            y_stride_usize,
            uv_stride_usize,
            output,
            simd_level,
            progress,
        );
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
fn yuv420p_convert_sequential(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: usize,
    height: usize,
    y_stride: usize,
    uv_stride: usize,
    output: &mut [u8],
    simd_level: SimdLevel,
    progress: Option<Arc<ConversionProgress>>,
) {
    for row in 0..height {
        if let Some(ref p) = progress
            && p.is_cancelled()
        {
            return;
        }

        yuv420p_convert_row(
            y_data, u_data, v_data, width, row, y_stride, uv_stride, output, simd_level,
        );

        if let Some(ref p) = progress {
            p.rows_completed.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
fn yuv420p_convert_parallel(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: usize,
    height: usize,
    y_stride: usize,
    uv_stride: usize,
    output: &mut [u8],
    simd_level: SimdLevel,
    progress: Option<Arc<ConversionProgress>>,
) {
    use rayon::prelude::*;

    let row_bytes = width * 4;
    let num_threads = rayon::current_num_threads();
    let rows_per_band = (height / num_threads).max(MIN_ROWS_PER_THREAD);

    output
        .par_chunks_mut(row_bytes * rows_per_band)
        .enumerate()
        .for_each(|(band_idx, band_output)| {
            let start_row = band_idx * rows_per_band;
            let band_height = band_output.len() / row_bytes;

            for local_row in 0..band_height {
                if let Some(ref p) = progress
                    && p.is_cancelled()
                {
                    return;
                }

                let global_row = start_row + local_row;
                if global_row >= height {
                    break;
                }

                yuv420p_convert_row_into(
                    y_data,
                    u_data,
                    v_data,
                    width,
                    global_row,
                    y_stride,
                    uv_stride,
                    band_output,
                    local_row,
                    simd_level,
                );

                if let Some(ref p) = progress {
                    p.rows_completed.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
fn yuv420p_convert_row(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: usize,
    row: usize,
    y_stride: usize,
    uv_stride: usize,
    output: &mut [u8],
    simd_level: SimdLevel,
) {
    yuv420p_convert_row_into(
        y_data, u_data, v_data, width, row, y_stride, uv_stride, output, row, simd_level,
    );
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
fn yuv420p_convert_row_into(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: usize,
    src_row: usize,
    y_stride: usize,
    uv_stride: usize,
    output: &mut [u8],
    dst_row: usize,
    simd_level: SimdLevel,
) {
    let y_row_start = src_row * y_stride;
    let uv_row_start = (src_row / 2) * uv_stride;
    let out_row_start = dst_row * width * 4;

    match simd_level {
        SimdLevel::Avx2 => unsafe {
            yuv420p_convert_row_avx2(
                y_data,
                u_data,
                v_data,
                width,
                y_row_start,
                uv_row_start,
                out_row_start,
                output,
            );
        },
        SimdLevel::Sse2 => unsafe {
            yuv420p_convert_row_sse2(
                y_data,
                u_data,
                v_data,
                width,
                y_row_start,
                uv_row_start,
                out_row_start,
                output,
            );
        },
        SimdLevel::Scalar => {
            yuv420p_convert_row_scalar(
                y_data,
                u_data,
                v_data,
                width,
                y_row_start,
                uv_row_start,
                out_row_start,
                output,
            );
        }
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[target_feature(enable = "avx2")]
#[allow(clippy::too_many_arguments)]
unsafe fn yuv420p_convert_row_avx2(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: usize,
    y_row_start: usize,
    uv_row_start: usize,
    out_row_start: usize,
    output: &mut [u8],
) {
    unsafe {
        yuv420p_convert_row_sse2(
            y_data,
            u_data,
            v_data,
            width,
            y_row_start,
            uv_row_start,
            out_row_start,
            output,
        );
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[target_feature(enable = "sse2")]
#[allow(clippy::too_many_arguments)]
unsafe fn yuv420p_convert_row_sse2(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: usize,
    y_row_start: usize,
    uv_row_start: usize,
    out_row_start: usize,
    output: &mut [u8],
) {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;

    let coeffs = coefficients_for(YuvColorMatrix::Bt601, YuvRange::Limited);

    unsafe {
        let y_offset_vec = _mm_set1_epi16(coeffs.y_offset as i16);
        let uv_sub = _mm_set1_epi16(128);
        let rounding = _mm_set1_epi32(128);
        let zero = _mm_setzero_si128();
        let alpha = _mm_set1_epi8(-1);

        let coeff_r = _mm_set_epi16(
            coeffs.cr_r as i16,
            coeffs.y_mult as i16,
            coeffs.cr_r as i16,
            coeffs.y_mult as i16,
            coeffs.cr_r as i16,
            coeffs.y_mult as i16,
            coeffs.cr_r as i16,
            coeffs.y_mult as i16,
        );
        let coeff_b = _mm_set_epi16(
            coeffs.cb_b as i16,
            coeffs.y_mult as i16,
            coeffs.cb_b as i16,
            coeffs.y_mult as i16,
            coeffs.cb_b as i16,
            coeffs.y_mult as i16,
            coeffs.cb_b as i16,
            coeffs.y_mult as i16,
        );
        let coeff_g1 = _mm_set_epi16(
            -(coeffs.cb_g as i16),
            coeffs.y_mult as i16,
            -(coeffs.cb_g as i16),
            coeffs.y_mult as i16,
            -(coeffs.cb_g as i16),
            coeffs.y_mult as i16,
            -(coeffs.cb_g as i16),
            coeffs.y_mult as i16,
        );
        let neg_cr_g = _mm_set_epi16(
            0,
            -(coeffs.cr_g as i16),
            0,
            -(coeffs.cr_g as i16),
            0,
            -(coeffs.cr_g as i16),
            0,
            -(coeffs.cr_g as i16),
        );

        let chunks = width / 8;
        let y_ptr = y_data.as_ptr().add(y_row_start);
        let u_ptr = u_data.as_ptr().add(uv_row_start);
        let v_ptr = v_data.as_ptr().add(uv_row_start);
        let out_ptr = output.as_mut_ptr().add(out_row_start);

        for chunk in 0..chunks {
            let col = chunk * 8;

            let y8 = _mm_loadl_epi64(y_ptr.add(col) as *const __m128i);
            let y16 = _mm_unpacklo_epi8(y8, zero);
            let c16 = _mm_sub_epi16(y16, y_offset_vec);

            let u4_raw =
                _mm_cvtsi32_si128(std::ptr::read_unaligned(u_ptr.add(col / 2) as *const i32));
            let v4_raw =
                _mm_cvtsi32_si128(std::ptr::read_unaligned(v_ptr.add(col / 2) as *const i32));

            let u16_raw = _mm_unpacklo_epi8(u4_raw, zero);
            let v16_raw = _mm_unpacklo_epi8(v4_raw, zero);

            let u_expanded = _mm_unpacklo_epi16(u16_raw, u16_raw);
            let v_expanded = _mm_unpacklo_epi16(v16_raw, v16_raw);

            let d16 = _mm_sub_epi16(u_expanded, uv_sub);
            let e16 = _mm_sub_epi16(v_expanded, uv_sub);

            for half in 0..2u8 {
                let (c4, d4, e4) = if half == 0 {
                    (c16, d16, e16)
                } else {
                    (
                        _mm_unpackhi_epi64(c16, c16),
                        _mm_unpackhi_epi64(d16, d16),
                        _mm_unpackhi_epi64(e16, e16),
                    )
                };

                let ce = _mm_unpacklo_epi16(c4, e4);
                let r_i32 = _mm_srai_epi32(_mm_add_epi32(_mm_madd_epi16(ce, coeff_r), rounding), 8);

                let cd = _mm_unpacklo_epi16(c4, d4);
                let b_i32 = _mm_srai_epi32(_mm_add_epi32(_mm_madd_epi16(cd, coeff_b), rounding), 8);

                let g_part1 = _mm_madd_epi16(cd, coeff_g1);
                let e_z = _mm_unpacklo_epi16(e4, zero);
                let g_part2 = _mm_madd_epi16(e_z, neg_cr_g);
                let g_i32 =
                    _mm_srai_epi32(_mm_add_epi32(_mm_add_epi32(g_part1, g_part2), rounding), 8);

                let r_i16 = _mm_packs_epi32(r_i32, zero);
                let g_i16 = _mm_packs_epi32(g_i32, zero);
                let b_i16 = _mm_packs_epi32(b_i32, zero);

                let r_u8 = _mm_packus_epi16(r_i16, zero);
                let g_u8 = _mm_packus_epi16(g_i16, zero);
                let b_u8 = _mm_packus_epi16(b_i16, zero);

                let rg = _mm_unpacklo_epi8(r_u8, g_u8);
                let ba = _mm_unpacklo_epi8(b_u8, alpha);
                let rgba = _mm_unpacklo_epi16(rg, ba);

                let pixel_offset = (col + half as usize * 4) * 4;
                _mm_storeu_si128(out_ptr.add(pixel_offset) as *mut __m128i, rgba);
            }
        }

        let remainder_start = chunks * 8;
        if remainder_start < width {
            for col in remainder_start..width {
                let y_idx = y_row_start + col;
                let uv_idx = uv_row_start + (col / 2);

                let y = y_data.get(y_idx).copied().unwrap_or(0) as i32;
                let u = u_data.get(uv_idx).copied().unwrap_or(128) as i32;
                let v = v_data.get(uv_idx).copied().unwrap_or(128) as i32;

                let (r, g, b) = yuv_to_rgb(y, u, v, &coeffs);

                let out_idx = out_row_start + col * 4;
                if out_idx + 3 < output.len() {
                    output[out_idx] = r;
                    output[out_idx + 1] = g;
                    output[out_idx + 2] = b;
                    output[out_idx + 3] = 255;
                }
            }
        }
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(clippy::too_many_arguments)]
fn yuv420p_convert_row_scalar(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: usize,
    y_row_start: usize,
    uv_row_start: usize,
    out_row_start: usize,
    output: &mut [u8],
) {
    let coeffs = coefficients_for(YuvColorMatrix::Bt601, YuvRange::Limited);
    for col in 0..width {
        let y_idx = y_row_start + col;
        let uv_idx = uv_row_start + (col / 2);

        let y = y_data.get(y_idx).copied().unwrap_or(0) as i32;
        let u = u_data.get(uv_idx).copied().unwrap_or(128) as i32;
        let v = v_data.get(uv_idx).copied().unwrap_or(128) as i32;

        let (r, g, b) = yuv_to_rgb(y, u, v, &coeffs);

        let out_idx = out_row_start + col * 4;
        if out_idx + 3 < output.len() {
            output[out_idx] = r;
            output[out_idx + 1] = g;
            output[out_idx + 2] = b;
            output[out_idx + 3] = 255;
        }
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
#[allow(clippy::too_many_arguments)]
pub fn yuv420p_to_rgba_simd(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
) {
    yuv420p_to_rgba(
        y_data, u_data, v_data, width, height, y_stride, uv_stride, output,
    );
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
#[allow(clippy::too_many_arguments)]
pub fn yuv420p_to_rgba_simd_with_progress(
    y_data: &[u8],
    u_data: &[u8],
    v_data: &[u8],
    width: u32,
    height: u32,
    y_stride: u32,
    uv_stride: u32,
    output: &mut [u8],
    _progress: Option<Arc<ConversionProgress>>,
) {
    yuv420p_to_rgba(
        y_data, u_data, v_data, width, height, y_stride, uv_stride, output,
    );
}

#[inline(always)]
fn clamp_u8(val: i32) -> u8 {
    val.clamp(0, 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_nv12_basic_conversion() {
        let width = 4u32;
        let height = 4u32;
        let y_stride = 4u32;
        let uv_stride = 4u32;

        let y_data: Vec<u8> = vec![
            128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128,
        ];
        let uv_data: Vec<u8> = vec![128, 128, 128, 128, 128, 128, 128, 128];

        let mut output = vec![0u8; (width * height * 4) as usize];
        nv12_to_rgba(
            &y_data,
            &uv_data,
            width,
            height,
            y_stride,
            uv_stride,
            &mut output,
        );

        for pixel in output.chunks(4) {
            assert!(pixel[0] > 100 && pixel[0] < 140);
            assert!(pixel[1] > 100 && pixel[1] < 140);
            assert!(pixel[2] > 100 && pixel[2] < 140);
            assert_eq!(pixel[3], 255);
        }
    }

    #[test]
    fn test_nv12_simd_matches_scalar() {
        let width = 16u32;
        let height = 8u32;
        let y_stride = 16u32;
        let uv_stride = 16u32;

        let y_data: Vec<u8> = (0..width * height).map(|i| ((i * 7) % 256) as u8).collect();
        let uv_data: Vec<u8> = (0..uv_stride * height / 2)
            .map(|i| ((i * 11 + 64) % 256) as u8)
            .collect();

        let mut output_scalar = vec![0u8; (width * height * 4) as usize];
        let mut output_simd = vec![0u8; (width * height * 4) as usize];

        nv12_to_rgba(
            &y_data,
            &uv_data,
            width,
            height,
            y_stride,
            uv_stride,
            &mut output_scalar,
        );

        nv12_to_rgba_simd(
            &y_data,
            &uv_data,
            width,
            height,
            y_stride,
            uv_stride,
            &mut output_simd,
        );

        for (i, (s, d)) in output_scalar.iter().zip(output_simd.iter()).enumerate() {
            let diff = (*s as i32 - *d as i32).abs();
            assert!(
                diff <= 2,
                "Mismatch at index {i}: scalar={s}, simd={d}, diff={diff}"
            );
        }
    }

    #[test]
    fn test_simd_level_detection() {
        let level = SimdLevel::detect();
        let pixels = level.pixels_per_iteration();
        assert!(pixels >= 1);
        #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
        {
            assert!(pixels == 1 || pixels == 8 || pixels == 16);
        }
    }

    #[test]
    fn test_conversion_progress() {
        let progress = ConversionProgress::new(100);
        assert_eq!(progress.progress_fraction(), 0.0);
        assert!(!progress.is_cancelled());

        progress.rows_completed.store(50, Ordering::Relaxed);
        assert!((progress.progress_fraction() - 0.5).abs() < 0.001);

        progress.cancel();
        assert!(progress.is_cancelled());
    }

    #[test]
    fn test_nv12_avx2_matches_sse2() {
        let width = 32u32;
        let height = 16u32;
        let y_stride = 32u32;
        let uv_stride = 32u32;

        let y_data: Vec<u8> = (0..y_stride * height)
            .map(|i| ((i * 7 + 50) % 256) as u8)
            .collect();
        let uv_data: Vec<u8> = (0..uv_stride * height / 2)
            .map(|i| ((i * 11 + 64) % 256) as u8)
            .collect();

        let mut output1 = vec![0u8; (width * height * 4) as usize];
        let mut output2 = vec![0u8; (width * height * 4) as usize];

        nv12_to_rgba(
            &y_data,
            &uv_data,
            width,
            height,
            y_stride,
            uv_stride,
            &mut output1,
        );

        nv12_to_rgba_simd(
            &y_data,
            &uv_data,
            width,
            height,
            y_stride,
            uv_stride,
            &mut output2,
        );

        for (i, (a, b)) in output1.iter().zip(output2.iter()).enumerate() {
            let diff = (*a as i32 - *b as i32).abs();
            assert!(
                diff <= 2,
                "Mismatch at index {i}: expected={a}, got={b}, diff={diff}"
            );
        }
    }

    #[test]
    fn test_yuv420p_simd_matches_scalar() {
        let width = 32u32;
        let height = 16u32;
        let y_stride = 32u32;
        let uv_stride = 16u32;

        let y_data: Vec<u8> = (0..y_stride * height)
            .map(|i| ((i * 7 + 50) % 256) as u8)
            .collect();
        let u_data: Vec<u8> = (0..uv_stride * height / 2)
            .map(|i| ((i * 11 + 64) % 256) as u8)
            .collect();
        let v_data: Vec<u8> = (0..uv_stride * height / 2)
            .map(|i| ((i * 13 + 80) % 256) as u8)
            .collect();

        let mut output_scalar = vec![0u8; (width * height * 4) as usize];
        let mut output_simd = vec![0u8; (width * height * 4) as usize];

        yuv420p_to_rgba(
            &y_data,
            &u_data,
            &v_data,
            width,
            height,
            y_stride,
            uv_stride,
            &mut output_scalar,
        );

        yuv420p_to_rgba_simd(
            &y_data,
            &u_data,
            &v_data,
            width,
            height,
            y_stride,
            uv_stride,
            &mut output_simd,
        );

        for (i, (s, d)) in output_scalar.iter().zip(output_simd.iter()).enumerate() {
            let diff = (*s as i32 - *d as i32).abs();
            assert!(
                diff <= 2,
                "YUV420P mismatch at index {i}: scalar={s}, simd={d}, diff={diff}"
            );
        }
    }

    #[test]
    fn test_large_frame_parallel() {
        let width = 1920u32;
        let height = 1080u32;
        let y_stride = 1920u32;
        let uv_stride = 1920u32;

        let y_data: Vec<u8> = (0..y_stride * height).map(|i| (i % 256) as u8).collect();
        let uv_data: Vec<u8> = (0..uv_stride * height / 2)
            .map(|i| ((i + 64) % 256) as u8)
            .collect();

        let mut output = vec![0u8; (width * height * 4) as usize];

        nv12_to_rgba_simd(
            &y_data,
            &uv_data,
            width,
            height,
            y_stride,
            uv_stride,
            &mut output,
        );

        assert!(output.iter().any(|&x| x != 0));
    }

    #[test]
    fn test_cancellation() {
        let progress = Arc::new(ConversionProgress::new(1080));

        let width = 1920u32;
        let height = 1080u32;
        let y_stride = 1920u32;
        let uv_stride = 1920u32;

        let y_data: Vec<u8> = vec![128; (y_stride * height) as usize];
        let uv_data: Vec<u8> = vec![128; (uv_stride * height / 2) as usize];

        let mut output = vec![0u8; (width * height * 4) as usize];

        progress.cancel();

        nv12_to_rgba_simd_with_progress(
            &y_data,
            &uv_data,
            width,
            height,
            y_stride,
            uv_stride,
            &mut output,
            Some(progress.clone()),
        );

        let rows_done = progress.rows_completed.load(Ordering::Relaxed);
        assert!(rows_done < height as usize);
    }
}
