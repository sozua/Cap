use cap_camera::CapturedFrame;

use crate::CapturedFrameExt;

#[derive(thiserror::Error, Debug)]
pub enum AsFFmpegError {
    #[error("Invalid frame data size: expected {expected}, got {got}")]
    InvalidDataSize { expected: usize, got: usize },
    #[error("FFmpeg error: {0}")]
    FFmpeg(String),
}

impl CapturedFrameExt for CapturedFrame {
    fn as_ffmpeg(&self) -> Result<ffmpeg::frame::Video, AsFFmpegError> {
        let native = self.native();
        let width = native.width();
        let height = native.height();
        let data = native.data();

        let expected_size = (width * height * 3) as usize;
        if data.len() < expected_size {
            return Err(AsFFmpegError::InvalidDataSize {
                expected: expected_size,
                got: data.len(),
            });
        }

        let mut ff_frame = ffmpeg::frame::Video::new(ffmpeg::format::Pixel::RGB24, width, height);

        let src_stride = (width * 3) as usize;
        let dest_stride = ff_frame.stride(0);
        let dest_bytes = ff_frame.data_mut(0);

        for y in 0..height as usize {
            let src_start = y * src_stride;
            let src_end = src_start + src_stride;
            let dest_start = y * dest_stride;
            let dest_end = dest_start + src_stride;

            dest_bytes[dest_start..dest_end].copy_from_slice(&data[src_start..src_end]);
        }

        Ok(ff_frame)
    }
}
