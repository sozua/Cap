use std::sync::Arc;

use super::VideoFrame;
use cap_timestamp::Timestamp;

#[derive(Clone)]
pub struct NativeCameraFrame {
    pub data: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub timestamp: Timestamp,
}

impl VideoFrame for NativeCameraFrame {
    fn timestamp(&self) -> Timestamp {
        self.timestamp
    }
}
