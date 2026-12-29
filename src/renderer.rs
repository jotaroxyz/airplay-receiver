use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;

use rust_airplay::{
    AudioConfig, AudioStream, RenderError, Renderer, VideoCodec, VideoConfig, VideoFrame,
    VideoStream, Volume,
};

use crate::decoder::H264Decoder;
use crate::state::{MSG_MIRROR_CLOSE, MSG_MIRROR_FRAME, MSG_MIRROR_SHOW, SharedState};

const MAX_QUEUED_FRAMES: usize = 900;
const MAX_QUEUED_BYTES: usize = 64 * 1024 * 1024;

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
        let queue = Arc::new(StreamQueue::new());
        let worker_queue = Arc::clone(&queue);
        let worker_shared = Arc::clone(&self.shared);
        let worker = std::thread::Builder::new()
            .name(format!("airplay-video-{stream_id}"))
            .spawn(move || decode_stream(worker_shared, stream_id, worker_queue, decoder))
            .map_err(|error| RenderError::Failed(format!("cannot start video thread: {error}")))?;
        self.shared.frame_pending.store(false, Ordering::Release);
        self.shared.active_stream.store(stream_id, Ordering::SeqCst);
        log::info!("mirror stream {stream_id} opened");
        Ok(Box::new(DesktopVideoStream {
            shared: Arc::clone(&self.shared),
            stream_id,
            queue,
            worker: Mutex::new(Some(worker)),
        }))
    }

    fn set_volume(&self, _volume: Volume) -> Result<(), RenderError> {
        Ok(())
    }
}

struct QueuedFrame {
    data: Vec<u8>,
    generation: u64,
}

struct QueueState {
    frames: VecDeque<QueuedFrame>,
    bytes: usize,
    generation: u64,
    waiting_keyframe: bool,
    closed: bool,
}

struct StreamQueue {
    state: Mutex<QueueState>,
    ready: Condvar,
}

impl StreamQueue {
    fn new() -> Self {
        Self {
            state: Mutex::new(QueueState {
                frames: VecDeque::new(),
                bytes: 0,
                generation: 0,
                waiting_keyframe: true,
                closed: false,
            }),
            ready: Condvar::new(),
        }
    }
}

struct DesktopVideoStream {
    shared: Arc<SharedState>,
    stream_id: u64,
    queue: Arc<StreamQueue>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl fmt::Debug for DesktopVideoStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DesktopVideoStream")
            .field("stream_id", &self.stream_id)
            .finish()
    }
}

impl DesktopVideoStream {
    fn shutdown(&self, notify_ui: bool) {
        {
            let mut state = lock(&self.queue.state);
            if state.closed {
                return;
            }
            state.closed = true;
            state.frames.clear();
            state.bytes = 0;
            state.generation = state.generation.wrapping_add(1);
            self.queue.ready.notify_all();
        }
        let worker = lock(&self.worker).take();
        if let Some(worker) = worker {
            let _ = worker.join();
        }
        if notify_ui {
            self.shared.post(MSG_MIRROR_CLOSE, self.stream_id as usize);
        }
    }
}

impl VideoStream for DesktopVideoStream {
    fn push(&self, frame: VideoFrame) -> Result<(), RenderError> {
        if self.shared.active_stream.load(Ordering::Acquire) != self.stream_id
            || self.shared.dismissed_stream.load(Ordering::Acquire) == self.stream_id
        {
            return Ok(());
        }
        let mut state = lock(&self.queue.state);
        if state.closed {
            return Ok(());
        }
        if state.waiting_keyframe {
            if !frame.keyframe {
                return Ok(());
            }
            state.waiting_keyframe = false;
        }
        if state.frames.len() >= MAX_QUEUED_FRAMES
            || state.bytes.saturating_add(frame.data.len()) > MAX_QUEUED_BYTES
        {
            state.frames.clear();
            state.bytes = 0;
            state.generation = state.generation.wrapping_add(1);
            state.waiting_keyframe = !frame.keyframe;
            log::warn!("video queue overflowed; waiting for the next keyframe");
            if !frame.keyframe {
                return Ok(());
            }
        }
        state.bytes += frame.data.len();
        let generation = state.generation;
        state.frames.push_back(QueuedFrame {
            data: frame.data,
            generation,
        });
        drop(state);
        self.queue.ready.notify_one();
        Ok(())
    }

    fn flush(&self) -> Result<(), RenderError> {
        let mut state = lock(&self.queue.state);
        state.frames.clear();
        state.bytes = 0;
        state.generation = state.generation.wrapping_add(1);
        state.waiting_keyframe = true;
        Ok(())
    }

    fn close(&self) -> Result<(), RenderError> {
        self.shutdown(true);
        Ok(())
    }
}

impl Drop for DesktopVideoStream {
    fn drop(&mut self) {
        self.shutdown(true);
    }
}

fn decode_stream(
    shared: Arc<SharedState>,
    stream_id: u64,
    queue: Arc<StreamQueue>,
    mut decoder: H264Decoder,
) {
    let mut scratch = Vec::new();
    let mut decoder_generation = 0u64;
    let mut shown = false;
    let mut saw_frame = false;
    let mut last_size = None;
    loop {
        let frame = {
            let mut state = lock(&queue.state);
            loop {
                if let Some(frame) = state.frames.pop_front() {
                    state.bytes = state.bytes.saturating_sub(frame.data.len());
                    break frame;
                }
                if state.closed {
                    return;
                }
                state = queue
                    .ready
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        {
            let state = lock(&queue.state);
            if state.closed || frame.generation != state.generation {
                continue;
            }
        }
        let new_sequence = saw_frame && H264Decoder::starts_new_sequence(&frame.data);
        saw_frame = true;
        if frame.generation != decoder_generation || new_sequence {
            match H264Decoder::new() {
                Ok(fresh) => {
                    decoder = fresh;
                    scratch.clear();
                    decoder_generation = frame.generation;
                }
                Err(error) => {
                    log::warn!("cannot reset h264 decoder: {error}");
                    continue;
                }
            }
        }
        let Some((width, height)) = decoder.decode(&frame.data, &mut scratch) else {
            continue;
        };
        if last_size != Some((width, height)) {
            last_size = Some((width, height));
            log::info!("mirror stream {stream_id} picture {width}x{height}");
        }
        if shared.active_stream.load(Ordering::Acquire) != stream_id {
            return;
        }
        if shared.dismissed_stream.load(Ordering::Acquire) == stream_id {
            let mut state = lock(&queue.state);
            state.frames.clear();
            state.bytes = 0;
            return;
        }
        {
            let state = lock(&queue.state);
            if state.closed || frame.generation != state.generation {
                continue;
            }
        }
        let previous = {
            let mut store = lock(&shared.frame);
            store.width = width;
            store.height = height;
            store.version = store.version.wrapping_add(1);
            std::mem::replace(&mut store.pixels, Arc::new(std::mem::take(&mut scratch)))
        };
        scratch = Arc::try_unwrap(previous).unwrap_or_default();
        if !shown {
            shown = true;
            shared.post(MSG_MIRROR_SHOW, stream_id as usize);
        } else if !shared.frame_pending.swap(true, Ordering::AcqRel) {
            shared.post(MSG_MIRROR_FRAME, stream_id as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_airplay::VideoCodec;
    use std::time::{Duration, Instant};

    use crate::decoder::sample_access_units;

    fn wait_for(mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out waiting for decoder");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn burst_frames_decode_asynchronously_and_flush_waits_for_a_keyframe() {
        let shared = Arc::new(SharedState::new("Test".to_string()));
        let renderer = DesktopRenderer::new(Arc::clone(&shared));
        let stream = renderer
            .open_video(VideoConfig {
                width: Some(320),
                height: Some(240),
                codec: VideoCodec::H264,
            })
            .unwrap();

        let units = sample_access_units();
        for (index, unit) in units.iter().enumerate() {
            stream
                .push(VideoFrame {
                    data: unit.to_vec(),
                    timestamp: index as u64 * 3000,
                    keyframe: index == 0,
                })
                .unwrap();
        }
        wait_for(|| lock(&shared.frame).version == units.len() as u64);
        let (width, height, before_flush) = {
            let store = lock(&shared.frame);
            (store.width, store.height, store.version)
        };
        assert_eq!((width, height), (320, 240));

        stream.flush().unwrap();
        stream
            .push(VideoFrame {
                data: units[1].to_vec(),
                timestamp: 0,
                keyframe: false,
            })
            .unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(lock(&shared.frame).version, before_flush);
        stream
            .push(VideoFrame {
                data: units[0].to_vec(),
                timestamp: 0,
                keyframe: true,
            })
            .unwrap();
        wait_for(|| lock(&shared.frame).version == before_flush + 1);
        stream.close().unwrap();
    }

    #[test]
    fn held_frame_snapshot_is_not_mutated_by_publication() {
        let shared = Arc::new(SharedState::new("Test".to_string()));
        let renderer = DesktopRenderer::new(Arc::clone(&shared));
        let stream = renderer
            .open_video(VideoConfig {
                width: Some(320),
                height: Some(240),
                codec: VideoCodec::H264,
            })
            .unwrap();

        let units = sample_access_units();
        stream
            .push(VideoFrame {
                data: units[0].to_vec(),
                timestamp: 0,
                keyframe: true,
            })
            .unwrap();
        wait_for(|| lock(&shared.frame).version == 1);
        let snapshot = lock(&shared.frame).clone();
        let original: Vec<u8> = snapshot.pixels.as_ref().clone();

        for (index, unit) in units.iter().enumerate().skip(1).take(2) {
            stream
                .push(VideoFrame {
                    data: unit.to_vec(),
                    timestamp: index as u64 * 3000,
                    keyframe: false,
                })
                .unwrap();
        }
        wait_for(|| lock(&shared.frame).version == 3);

        assert_eq!(snapshot.version, 1);
        assert_eq!(*snapshot.pixels, original);
        let store = lock(&shared.frame);
        assert_eq!(store.version, 3);
        assert!(!Arc::ptr_eq(&snapshot.pixels, &store.pixels));
        drop(store);
        stream.close().unwrap();
    }
}
