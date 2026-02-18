use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use libpulse_binding::context::{Context, FlagSet as ContextFlagSet, State as ContextState};
use libpulse_binding::def::BufferAttr;
use libpulse_binding::mainloop::threaded::Mainloop;
use libpulse_binding::proplist::Proplist;
use libpulse_binding::sample::{Format, Spec};
use libpulse_binding::stream::Direction;
use libpulse_simple_binding::Simple;
use tracing::{debug, error, info, warn};

use crate::Result;

const DEFAULT_SAMPLE_RATE: u32 = 48000;
const DEFAULT_CHANNELS: u8 = 2;
const TARGET_LATENCY_MS: u32 = 10;

#[derive(Debug, Clone)]
pub struct AudioConfig {
    pub sample_rate: u32,
    pub channels: u8,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            sample_rate: DEFAULT_SAMPLE_RATE,
            channels: DEFAULT_CHANNELS,
        }
    }
}

pub fn query_source_config(source_name: Option<&str>) -> AudioConfig {
    let source = source_name
        .map(|s| s.to_string())
        .or_else(get_default_monitor_source);

    let config = query_source_config_inner(source.as_deref()).unwrap_or_else(|| {
        warn!(
            "Could not query audio device capabilities, using defaults: {}Hz, {} channels",
            DEFAULT_SAMPLE_RATE, DEFAULT_CHANNELS
        );
        AudioConfig::default()
    });

    debug!(
        "Audio configuration for {:?}: {}Hz, {} channels",
        source, config.sample_rate, config.channels
    );

    config
}

fn query_source_config_inner(source_name: Option<&str>) -> Option<AudioConfig> {
    let mut mainloop = Mainloop::new()?;

    let mut proplist = Proplist::new()?;
    proplist
        .set_str(
            libpulse_binding::proplist::properties::APPLICATION_NAME,
            "Cap",
        )
        .ok()?;

    let mut context = Context::new_with_proplist(&mainloop, "Cap", &proplist)?;

    let config: Rc<RefCell<Option<AudioConfig>>> = Rc::new(RefCell::new(None));
    let operation_done = Rc::new(RefCell::new(false));

    mainloop.lock();

    if context
        .connect(None, ContextFlagSet::NOFLAGS, None)
        .is_err()
    {
        mainloop.unlock();
        return None;
    }

    if mainloop.start().is_err() {
        mainloop.unlock();
        return None;
    }

    loop {
        match context.get_state() {
            ContextState::Ready => break,
            ContextState::Failed | ContextState::Terminated => {
                mainloop.unlock();
                mainloop.stop();
                return None;
            }
            _ => {
                mainloop.wait();
            }
        }
    }

    let introspector = context.introspect();
    let config_clone = Rc::clone(&config);
    let operation_done_clone = Rc::clone(&operation_done);

    if let Some(name) = source_name {
        let source_name_owned = name.to_string();
        let _operation = introspector.get_source_info_by_name(&source_name_owned, move |result| {
            if let libpulse_binding::callbacks::ListResult::Item(info) = result {
                *config_clone.borrow_mut() = Some(AudioConfig {
                    sample_rate: info.sample_spec.rate,
                    channels: info.sample_spec.channels,
                });
            }
            *operation_done_clone.borrow_mut() = true;
        });
    } else {
        let _operation = introspector.get_server_info(move |info| {
            *config_clone.borrow_mut() = Some(AudioConfig {
                sample_rate: info.sample_spec.rate,
                channels: info.sample_spec.channels,
            });
            *operation_done_clone.borrow_mut() = true;
        });
    }

    while !*operation_done.borrow() {
        mainloop.wait();
    }

    mainloop.unlock();
    mainloop.stop();

    config.borrow().clone()
}

pub fn get_default_monitor_source() -> Option<String> {
    let mut mainloop = Mainloop::new()?;

    let mut proplist = Proplist::new()?;
    proplist
        .set_str(
            libpulse_binding::proplist::properties::APPLICATION_NAME,
            "Cap",
        )
        .ok()?;

    let mut context = Context::new_with_proplist(&mainloop, "Cap", &proplist)?;

    let default_sink: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let operation_done = Rc::new(RefCell::new(false));

    mainloop.lock();

    if context
        .connect(None, ContextFlagSet::NOFLAGS, None)
        .is_err()
    {
        mainloop.unlock();
        return None;
    }

    if mainloop.start().is_err() {
        mainloop.unlock();
        return None;
    }

    loop {
        match context.get_state() {
            ContextState::Ready => break,
            ContextState::Failed | ContextState::Terminated => {
                mainloop.unlock();
                mainloop.stop();
                return None;
            }
            _ => {
                mainloop.wait();
            }
        }
    }

    let introspector = context.introspect();
    let default_sink_clone = Rc::clone(&default_sink);
    let operation_done_clone = Rc::clone(&operation_done);

    let _operation = introspector.get_server_info(move |info| {
        if let Some(name) = info.default_sink_name.as_ref() {
            let sink_name: String = name.to_string();
            *default_sink_clone.borrow_mut() = Some(sink_name);
        }
        *operation_done_clone.borrow_mut() = true;
    });

    while !*operation_done.borrow() {
        mainloop.wait();
    }

    mainloop.unlock();
    mainloop.stop();

    let sink_name = default_sink.borrow().clone()?;
    if sink_name.is_empty() {
        return None;
    }

    Some(format!("{}.monitor", sink_name))
}

pub struct PulseAudioFrame {
    pub data: Vec<u8>,
    pub timestamp: Duration,
}

pub struct PulseAudioCapturer {
    running: Arc<AtomicBool>,
    sample_rate: u32,
    channels: u8,
    thread_handle: Option<std::thread::JoinHandle<()>>,
}

impl PulseAudioCapturer {
    pub fn new(_source_name: Option<&str>) -> Result<Self> {
        debug!("PulseAudio capturer created (lazy init - no PulseAudio connection yet)");
        Ok(Self {
            running: Arc::new(AtomicBool::new(false)),
            sample_rate: DEFAULT_SAMPLE_RATE,
            channels: DEFAULT_CHANNELS,
            thread_handle: None,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> u8 {
        self.channels
    }

    pub fn start(
        &mut self,
        source_name: Option<String>,
        mut callback: impl FnMut(PulseAudioFrame) + Send + 'static,
    ) -> Result<()> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(());
        }

        self.running.store(true, Ordering::SeqCst);

        let running = self.running.clone();
        let sample_rate = self.sample_rate;
        let channels = self.channels;

        let handle = std::thread::spawn(move || {
            let spec = Spec {
                format: Format::F32le,
                channels,
                rate: sample_rate,
            };

            let source = source_name.unwrap_or_else(|| "@DEFAULT_MONITOR@".to_string());
            let source_ref = source.as_str();

            info!("Starting PulseAudio capture from: {}", source_ref);

            let bytes_per_sample = 4;
            let frame_size = channels as usize * bytes_per_sample;
            let fragsize = (sample_rate as usize * TARGET_LATENCY_MS as usize * frame_size) / 1000;

            let buffer_attr = BufferAttr {
                maxlength: u32::MAX,
                tlength: u32::MAX,
                prebuf: u32::MAX,
                minreq: u32::MAX,
                fragsize: fragsize as u32,
            };

            let mut simple = match Simple::new(
                None,
                "Cap",
                Direction::Record,
                Some(source_ref),
                "System Audio Capture",
                &spec,
                None,
                Some(&buffer_attr),
            ) {
                Ok(s) => s,
                Err(e) => {
                    error!("Failed to create PulseAudio simple connection: {:?}", e);
                    return;
                }
            };

            let buffer_size = fragsize;
            let mut buffer = vec![0u8; buffer_size];

            let start_time = Instant::now();
            let mut consecutive_errors = 0u32;
            const MAX_RECONNECT_ATTEMPTS: u32 = 5;
            const RECONNECT_DELAY: Duration = Duration::from_millis(500);

            info!(
                "PulseAudio capture started, fragsize: {} bytes (~{}ms latency)",
                fragsize, TARGET_LATENCY_MS
            );

            while running.load(Ordering::SeqCst) {
                match simple.read(&mut buffer) {
                    Ok(_) => {
                        consecutive_errors = 0;
                        let wall_time = start_time.elapsed();
                        let latency = simple
                            .get_latency()
                            .ok()
                            .map(|l| Duration::from_micros(l.0))
                            .unwrap_or(Duration::ZERO);
                        let timestamp = wall_time.saturating_sub(latency);

                        let frame = PulseAudioFrame {
                            data: buffer.clone(),
                            timestamp,
                        };
                        callback(frame);
                    }
                    Err(e) => {
                        consecutive_errors += 1;
                        error!(
                            "PulseAudio read error ({}/{}): {:?}",
                            consecutive_errors, MAX_RECONNECT_ATTEMPTS, e
                        );
                        if consecutive_errors >= MAX_RECONNECT_ATTEMPTS {
                            error!("Too many consecutive PulseAudio read errors, stopping capture");
                            break;
                        }
                        warn!("Attempting to reconnect to PulseAudio...");
                        std::thread::sleep(RECONNECT_DELAY);
                        if !running.load(Ordering::SeqCst) {
                            break;
                        }
                        match Simple::new(
                            None,
                            "Cap",
                            Direction::Record,
                            Some(source_ref),
                            "System Audio Capture",
                            &spec,
                            None,
                            Some(&buffer_attr),
                        ) {
                            Ok(s) => {
                                info!("Successfully reconnected to PulseAudio");
                                simple = s;
                            }
                            Err(reconnect_err) => {
                                error!("Failed to reconnect to PulseAudio: {:?}", reconnect_err);
                                break;
                            }
                        }
                    }
                }
            }

            info!("PulseAudio capture stopped");
        });

        self.thread_handle = Some(handle);

        Ok(())
    }

    pub fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.thread_handle.take()
            && let Err(e) = handle.join()
        {
            warn!("PulseAudio capture thread panicked: {:?}", e);
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl Drop for PulseAudioCapturer {
    fn drop(&mut self) {
        self.stop();
    }
}
