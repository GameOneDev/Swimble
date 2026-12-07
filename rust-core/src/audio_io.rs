//! CoreAudio boundary: bounded SPSC queues, with no codec, lock, allocation,
//! networking, or file I/O in the exported capture/playback functions.
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use std::{
    cell::UnsafeCell,
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    time::Duration,
};
const CAPACITY: usize = 8192;
/// Largest capture callback accepted (split into CAPACITY blocks): 1 s at 384 kHz.
const MAX_CAPTURE_FRAMES: usize = 384_000;
/// Header of one captured block; its `len` samples are in the sample ring.
pub struct Capture {
    pub len: u32,
    pub rate: u32,
    pub target: i32,
}
/// Capture queue: samples are committed before the header that describes them.
struct CaptureTx {
    samples: rtrb::Producer<f32>,
    blocks: rtrb::Producer<Capture>,
}
struct CaptureRx {
    samples: rtrb::Consumer<f32>,
    blocks: rtrb::Consumer<Capture>,
}
impl CaptureRx {
    /// Pop the next block, replacing the contents of `out` with its samples.
    fn pop(&mut self, out: &mut Vec<f32>) -> Option<Capture> {
        let block = self.blocks.pop().ok()?;
        out.clear();
        // The producer commits the samples before pushing their header.
        if let Ok(chunk) = self.samples.read_chunk(block.len as usize) {
            let (a, b) = chunk.as_slices();
            out.extend_from_slice(a);
            out.extend_from_slice(b);
            chunk.commit_all();
        }
        Some(block)
    }
}
pub struct AudioPort {
    capture: UnsafeCell<CaptureTx>,
    input: Mutex<CaptureRx>,
    output: Mutex<rtrb::Producer<f32>>,
    playback: UnsafeCell<rtrb::Consumer<f32>>,
    capture_busy: AtomicBool,
    playback_busy: AtomicBool,
    pub active: AtomicBool,
    pub overruns: AtomicU64,
    pub underruns: AtomicU64,
    pub metrics: Mutex<crate::AudioMetrics>,
    pub diagnostics: AtomicBool,
    pub loopback: std::sync::atomic::AtomicU32,
    recorder: Mutex<Option<hound::WavWriter<std::io::BufWriter<std::fs::File>>>>,
}
// Each endpoint is used by exactly one hardware callback. Atomic try-guards
// reject accidental concurrent callbacks without waiting or aliasing UnsafeCell.
// Worker endpoints and recording lifetime are serialized independently.
unsafe impl Sync for AudioPort {}
impl AudioPort {
    pub fn new() -> Arc<Self> {
        // Sink-node capture delivers a block every I/O cycle (~3-10 ms);
        // 64 blocks keep roughly 100-600 ms of headroom for a stalled worker,
        // and 2^17 samples (~2.7 s at 48 kHz) hold their audio.
        let (bp, bc) = rtrb::RingBuffer::new(64);
        let (cp, cc) = rtrb::RingBuffer::new(1 << 19);
        let (sp, sc) = rtrb::RingBuffer::new(9600 * 2);
        Arc::new(Self {
            capture: UnsafeCell::new(CaptureTx {
                samples: cp,
                blocks: bp,
            }),
            input: Mutex::new(CaptureRx {
                samples: cc,
                blocks: bc,
            }),
            output: Mutex::new(sp),
            playback: UnsafeCell::new(sc),
            capture_busy: AtomicBool::new(false),
            playback_busy: AtomicBool::new(false),
            active: AtomicBool::new(false),
            overruns: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            metrics: Mutex::new(crate::AudioMetrics::default()),
            diagnostics: AtomicBool::new(false),
            loopback: std::sync::atomic::AtomicU32::new(0),
            recorder: Mutex::new(None),
        })
    }
    pub fn start_recording(&self, path: String) -> Result<(), hound::Error> {
        let file = hound::WavWriter::create(
            path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        *self.recorder.lock().unwrap() = Some(file);
        Ok(())
    }
    pub fn stop_recording(&self) {
        if let Some(file) = self.recorder.lock().unwrap().take() {
            let _ = file.finalize();
        }
    }
}
#[no_mangle]
pub unsafe extern "C" fn swimble_audio_release(handle: u64) {
    // Never unwind into CoreAudio/Swift.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if handle != 0 {
            drop(Arc::from_raw(handle as *const AudioPort));
        }
    }));
}
#[no_mangle]
pub unsafe extern "C" fn swimble_audio_active(handle: u64, active: bool) {
    // Never unwind into CoreAudio/Swift.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(p) = (handle as *const AudioPort).as_ref() {
            p.active.store(active, Ordering::Release);
            if !active {
                // Called only after the engine stops. Serialize with the producer
                // before draining old playback, so reconnect cannot replay a tail.
                let _producer = p.output.lock().unwrap_or_else(|e| e.into_inner());
                if !p.playback_busy.swap(true, Ordering::Acquire) {
                    while (&mut *p.playback.get()).pop().is_ok() {}
                    p.playback_busy.store(false, Ordering::Release);
                }
            }
        }
    }));
}
#[no_mangle]
pub unsafe extern "C" fn swimble_audio_capture(
    handle: u64,
    samples: *const f32,
    len: u32,
    rate: u32,
    gain: f32,
    target: i32,
) {
    // Never unwind into CoreAudio/Swift.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(p) = (handle as *const AudioPort).as_ref() else {
            return;
        };
        if !p.active.load(Ordering::Acquire)
            || samples.is_null()
            || len == 0
            || len as usize > MAX_CAPTURE_FRAMES
            || !(8000..=384000).contains(&rate)
            || !gain.is_finite()
        {
            return;
        }
        if p.capture_busy.swap(true, Ordering::Acquire) {
            p.overruns.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // Hardware buffers can exceed one block (taps deliver ~100 ms, so
        // 9600 frames at 96 kHz); split them instead of dropping them.
        let input = std::slice::from_raw_parts(samples, len as usize);
        let tx = &mut *p.capture.get();
        for part in input.chunks(CAPACITY) {
            // Check the header slot first: samples without a header would
            // desynchronize the queue.
            let chunk = if tx.blocks.is_full() {
                None
            } else {
                tx.samples.write_chunk_uninit(part.len()).ok()
            };
            let Some(chunk) = chunk else {
                p.overruns.fetch_add(1, Ordering::Relaxed);
                break;
            };
            chunk.fill_from_iter(part.iter().map(|&sample| {
                if sample.is_finite() {
                    (sample * gain).clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            }));
            let _ = tx.blocks.push(Capture {
                len: part.len() as u32,
                rate,
                target,
            });
        }
        p.capture_busy.store(false, Ordering::Release);
    }));
}
#[no_mangle]
pub unsafe extern "C" fn swimble_audio_playback(
    handle: u64,
    left: *mut f32,
    right: *mut f32,
    frames: u32,
    gain: f32,
) {
    // Never unwind into CoreAudio/Swift.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if left.is_null() || right.is_null() || frames as usize > CAPACITY {
            return;
        }
        let Some(p) = (handle as *const AudioPort).as_ref() else {
            return;
        };
        if p.playback_busy.swap(true, Ordering::Acquire) {
            std::ptr::write_bytes(left, 0, frames as usize);
            std::ptr::write_bytes(right, 0, frames as usize);
            return;
        }
        let consumer = &mut *p.playback.get();
        // One read commit per callback instead of an atomic store per sample.
        let chunk = consumer.read_chunk(consumer.slots().min(frames as usize * 2));
        let (a, b) = chunk.as_ref().map_or((&[][..], &[][..]), |c| c.as_slices());
        let mut queued = a.iter().chain(b).copied();
        let mut missing = false;
        for i in 0..frames as usize {
            let l = queued.next().unwrap_or_else(|| {
                missing = true;
                0.0
            });
            let r = queued.next().unwrap_or(0.0);
            *left.add(i) = (l * gain).clamp(-1.0, 1.0);
            *right.add(i) = (r * gain).clamp(-1.0, 1.0);
        }
        if let Ok(chunk) = chunk {
            chunk.commit_all();
        }
        if missing {
            p.underruns.fetch_add(1, Ordering::Relaxed);
        }
        p.playback_busy.store(false, Ordering::Release);
    }));
}
/// Worker period (capture drain and playback refill).
const WORKER_TICK: Duration = Duration::from_millis(5);

/// Start the audio worker of `client` on its own `std::thread` (not a tokio
/// task: plugin audio hooks run on it, outside the mixer lock, and must never
/// stall the runtime). It exits once the client is dropped.
pub fn start_worker(client: Weak<crate::MumbleClient>) {
    if client.upgrade().is_none() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("swimble-audio-worker".into())
        .spawn(move || worker_loop(client));
    if let Err(e) = spawned {
        eprintln!("[audio] worker thread failed to start: {e}");
    }
}

fn worker_loop(client: Weak<crate::MumbleClient>) {
    {
        let mut source_rate = 48000;
        let mut resampler: Option<SincFixedIn<f32>> = None;
        // Reused buffers: no per-block allocation on the audio worker.
        let mut resampled: Vec<Vec<f32>> = Vec::new();
        let mut input = Vec::<f32>::with_capacity(CAPACITY);
        let mut converted = Vec::<f32>::with_capacity(CAPACITY * 8);
        let mut speaker = vec![0.0f32; 960];
        // Queue only permitted recording audio and explicitly enabled local
        // preview audio. Closed-gate mic samples must never reach the WAV.
        let mut mic = VecDeque::<[f32; 2]>::with_capacity(19200);
        let mut was_transmitting = false;
        let mut next_tick = std::time::Instant::now();
        loop {
            // Fixed-rate schedule; missed ticks are skipped, not bunched.
            let now = std::time::Instant::now();
            if next_tick > now {
                std::thread::sleep(next_tick - now);
            }
            next_tick = (next_tick + WORKER_TICK).max(std::time::Instant::now());
            let Some(client) = client.upgrade() else {
                break;
            };
            let port = &client.audio_port;
            if !port.active.load(Ordering::Acquire) {
                while port.input.lock().unwrap().pop(&mut input).is_some() {}
                mic.clear();
                if let Some(converter) = resampler.as_mut() {
                    converter.reset();
                }
                if was_transmitting {
                    client.local_transmission_changed(false);
                }
                was_transmitting = false;
                drop(client);
                std::thread::sleep(Duration::from_millis(50));
                next_tick = std::time::Instant::now();
                continue;
            }
            let conn = client
                .plugin_connection_id()
                .map(crate::plugin_host::connections::ConnId);
            loop {
                let block = port.input.lock().unwrap().pop(&mut input);
                let Some(block) = block else { break };
                if source_rate != block.rate {
                    source_rate = block.rate;
                    resampler = if source_rate == 48000 {
                        None
                    } else {
                        SincFixedIn::new(
                            48000.0 / source_rate as f64,
                            1.0,
                            SincInterpolationParameters {
                                sinc_len: 128,
                                f_cutoff: 0.95,
                                interpolation: SincInterpolationType::Linear,
                                oversampling_factor: 128,
                                window: WindowFunction::BlackmanHarris2,
                            },
                            CAPACITY,
                            1,
                        )
                        .ok()
                    };
                    if let Some(converter) = resampler.as_ref() {
                        resampled = converter.output_buffer_allocate(true);
                    }
                }
                let transmitting = block.target >= 0;
                if transmitting != was_transmitting {
                    // A closed-gate buffer can otherwise survive in the sinc
                    // filter and leak into the next transmitted/recorded block.
                    if let Some(converter) = resampler.as_mut() {
                        converter.reset();
                    }
                    // Own talking state / SWIMBLE_EV_TRANSMISSION for plugins.
                    client.local_transmission_changed(transmitting);
                }
                was_transmitting = transmitting;
                converted.clear();
                if let Some(ref mut converter) = resampler {
                    let _ = converter.set_chunk_size(input.len());
                    if let Ok((_, n)) =
                        converter.process_into_buffer(&[&input], &mut resampled, None)
                    {
                        converted.extend_from_slice(&resampled[0][..n]);
                    }
                } else {
                    converted.extend_from_slice(&input);
                }
                // Plugin hooks and transmitted plugin sources, outside every
                // lock, before metering, recording and encoding.
                crate::audio_mixer::AudioMixer::process_capture(conn, &mut converted, transmitting);
                if mic.len() + converted.len() > 19200 {
                    mic.clear();
                }
                let loopback = port.loopback.load(Ordering::Relaxed);
                mic.extend(converted.iter().map(|&sample| {
                    [
                        if loopback == 1 { sample } else { 0.0 },
                        if transmitting { sample } else { 0.0 },
                    ]
                }));
                let mut metrics = port.metrics.lock().unwrap();
                let rms = (converted.iter().map(|x| x * x).sum::<f32>()
                    / converted.len().max(1) as f32)
                    .sqrt();
                metrics.mic_frames_processed += converted.len() as u64;
                metrics.mic_db = 20.0 * rms.max(1e-5).log10();
                metrics.transmitting = transmitting;
                if port.diagnostics.load(Ordering::Relaxed) {
                    metrics.mic_samples = converted.iter().rev().take(1024).copied().collect();
                }
                drop(metrics);
                let target = if loopback == 2 {
                    31
                } else {
                    block.target as u8
                };
                if transmitting {
                    client.push_mic_pcm_slice(&converted, Some(target));
                } else {
                    // Server loopback must obey the same gate: an echoed
                    // closed-gate mic would reenter the remote recording mix.
                    client.finish_mic_stream(if loopback == 2 { Some(31) } else { None });
                }
            }
            // Hardware consumption sets the sample clock; scheduler jitter never
            // consumes/discards mixer data or extends the recording timeline.
            for _ in 0..4 {
                if port.output.lock().unwrap().slots() < 19200 - 1920 {
                    break;
                }
                client.render_into(480, &mut speaker);
                let mut recorder = port.recorder.lock().unwrap();
                for frame in speaker.chunks_exact_mut(2) {
                    let [local, recorded] = mic.pop_front().unwrap_or([0.0; 2]);
                    if let Some(file) = recorder.as_mut() {
                        let _ = file.write_sample((recorded.clamp(-1.0, 1.0) * 32767.0) as i16);
                        let _ = file.write_sample(
                            (((frame[0] + frame[1]) * 0.5).clamp(-1.0, 1.0) * 32767.0) as i16,
                        );
                    }
                    // Local monitor audio is for playback only, never the
                    // remote recording track (including while PTT is closed).
                    if port.loopback.load(Ordering::Relaxed) == 1 {
                        frame[0] += local;
                        frame[1] += local;
                    }
                }
                drop(recorder);
                if port.diagnostics.load(Ordering::Relaxed) {
                    port.metrics
                        .lock()
                        .unwrap()
                        .speaker_samples
                        .clone_from(&speaker);
                }
                let mut producer = port.output.lock().unwrap();
                if port.active.load(Ordering::Acquire) {
                    if let Ok(chunk) = producer.write_chunk_uninit(speaker.len()) {
                        chunk.fill_from_iter(speaker.iter().copied());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_splits_buffers_larger_than_one_block() {
        let port = AudioPort::new();
        port.active.store(true, Ordering::Release);
        let handle = Arc::as_ptr(&port) as u64;
        // A 96 kHz tap buffer of ~100 ms is bigger than one block.
        let input = vec![0.25f32; 9600];
        unsafe { swimble_audio_capture(handle, input.as_ptr(), 9600, 96000, 2.0, 3) };
        let mut consumer = port.input.lock().unwrap();
        let mut total = 0;
        let mut blocks = 0;
        let mut samples = Vec::new();
        while let Some(block) = consumer.pop(&mut samples) {
            assert_eq!((block.rate, block.target), (96000, 3));
            assert_eq!(samples.len(), block.len as usize);
            assert!(samples.iter().all(|&s| s == 0.5));
            total += block.len;
            blocks += 1;
        }
        assert_eq!((total, blocks), (9600, 2));
        assert_eq!(port.overruns.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn stateful_resampling_preserves_duration_across_variable_blocks() {
        let mut converter = SincFixedIn::<f32>::new(
            48000.0 / 44100.0,
            1.0,
            SincInterpolationParameters {
                sinc_len: 128,
                f_cutoff: 0.95,
                interpolation: SincInterpolationType::Linear,
                oversampling_factor: 128,
                window: WindowFunction::BlackmanHarris2,
            },
            8192,
            1,
        )
        .unwrap();
        let mut produced = 0;
        for _ in 0..100 {
            converter.set_chunk_size(441).unwrap();
            produced += converter.process(&[vec![0.1; 441]], None).unwrap()[0].len();
        }
        assert!(
            (produced as i64 + converter.output_delay() as i64 - 48000).abs() < 10,
            "Unexpected resampler clock drift: {produced}"
        );
    }
}
