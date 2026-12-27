use std::fmt;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};

use rust_airplay::{
    AudioConfig, AudioStream, RenderError, Renderer, VideoCodec, VideoConfig, VideoFrame,
    VideoStream, Volume,
};

use crate::decoder::H264Decoder;
use crate::state::{MSG_MIRROR_CLOSE, MSG_MIRROR_FRAME, MSG_MIRROR_SHOW, SharedState};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Shows mirrored video in the desktop window; audio is not played.
pub struct DesktopRenderer {
    shared: Arc<SharedState>,
}

impl fmt::Debug for DesktopRenderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DesktopRenderer").finish_non_exhaustive()
    }
}

impl DesktopRenderer {
    pub fn new(shared: Arc<SharedState>) -> Self {
        Self { shared }
    }
}

impl Renderer for DesktopRenderer {
    fn open_audio(&self, config: AudioConfig) -> Result<Box<dyn AudioStream>, RenderError> {
        log::info!(
            "audio stream offered ({}), audio is not played",
            config.codec.name()
        );
        Err(RenderError::Unavailable(
            "audio playback is not supported".into(),
        ))
    }

    fn open_video(&self, config: VideoConfig) -> Result<Box<dyn VideoStream>, RenderError> {
        if config.codec != VideoCodec::H264 {
            return Err(RenderError::Unavailable(format!(
                "unsupported video codec {}",
                config.codec.name()
            )));
        }
        let decoder = H264Decoder::new().map_err(RenderError::Unavailable)?;
        let stream_id = self.shared.next_stream();
        self.shared.frame_pending.store(false, Ordering::Release);
        self.shared.active_stream.store(stream_id, Ordering::SeqCst);
        log::info!("mirror stream {stream_id} opened");
        Ok(Box::new(DesktopVideoStream {
            shared: Arc::clone(&self.shared),
            stream_id,
            inner: Mutex::new(StreamInner {
                decoder,
                scratch: Vec::new(),
                started: false,
                shown: false,
                closed: false,
            }),
        }))
    }

    fn set_volume(&self, _volume: Volume) -> Result<(), RenderError> {
        Ok(())
    }
}

struct StreamInner {
    decoder: H264Decoder,
    scratch: Vec<u8>,
    started: bool,
    shown: bool,
    closed: bool,
}

struct DesktopVideoStream {
    shared: Arc<SharedState>,
    stream_id: u64,
    inner: Mutex<StreamInner>,
}

impl fmt::Debug for DesktopVideoStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DesktopVideoStream")
            .field("stream_id", &self.stream_id)
            .finish()
    }
}

impl VideoStream for DesktopVideoStream {
    fn push(&self, frame: VideoFrame) -> Result<(), RenderError> {
        if self.shared.dismissed_stream.load(Ordering::Acquire) == self.stream_id {
            return Ok(());
        }
        let mut inner = lock(&self.inner);
        if !inner.started {
            if !frame.keyframe {
                return Ok(());
            }
            inner.started = true;
        }
        let mut scratch = std::mem::take(&mut inner.scratch);
        let size = inner.decoder.decode(&frame.data, &mut scratch);
        let Some((width, height)) = size else {
            inner.scratch = scratch;
            return Ok(());
        };
        {
            let mut store = lock(&self.shared.frame);
            store.width = width;
            store.height = height;
            std::mem::swap(&mut store.pixels, &mut scratch);
            store.version = store.version.wrapping_add(1);
        }
        inner.scratch = scratch;
        if !inner.shown {
            inner.shown = true;
            self.shared.post(MSG_MIRROR_SHOW, self.stream_id as usize);
        } else if !self.shared.frame_pending.swap(true, Ordering::AcqRel) {
            self.shared.post(MSG_MIRROR_FRAME, self.stream_id as usize);
        }
        Ok(())
    }

    fn flush(&self) -> Result<(), RenderError> {
        let mut inner = lock(&self.inner);
        inner.decoder = H264Decoder::new().map_err(RenderError::Failed)?;
        inner.started = false;
        Ok(())
    }

    fn close(&self) -> Result<(), RenderError> {
        let mut inner = lock(&self.inner);
        if !inner.closed {
            inner.closed = true;
            self.shared.post(MSG_MIRROR_CLOSE, self.stream_id as usize);
        }
        Ok(())
    }
}

impl Drop for DesktopVideoStream {
    fn drop(&mut self) {
        if let Ok(inner) = self.inner.lock()
            && !inner.closed
        {
            self.shared.post(MSG_MIRROR_CLOSE, self.stream_id as usize);
        }
    }
}
