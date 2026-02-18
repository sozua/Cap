use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use ashpd::desktop::{
    PersistMode,
    screencast::{CursorMode, Screencast, SourceType},
};
use enumflags2::BitFlags;
use tracing::{debug, info, warn};

use crate::{Error, Result};

const STORE_VERSION: u32 = 1;

#[derive(serde::Serialize, serde::Deserialize)]
struct PortalRestoreTokenStore {
    version: u32,
    tokens: HashMap<String, PortalRestoreTokenEntry>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PortalRestoreTokenEntry {
    token: String,
    created_at: u64,
}

fn cache_dir() -> PathBuf {
    let base = std::env::var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join(".cache")
        });
    base.join("cap")
}

fn restore_token_path() -> PathBuf {
    cache_dir().join("portal-restore-tokens.json")
}

fn legacy_restore_token_path() -> PathBuf {
    cache_dir().join("portal-restore-token")
}

fn source_key(source: CaptureSource) -> &'static str {
    match source {
        CaptureSource::Monitor => "monitor",
        CaptureSource::Window => "window",
        CaptureSource::Both => "both",
    }
}

fn read_store() -> Option<PortalRestoreTokenStore> {
    let data = std::fs::read_to_string(restore_token_path()).ok()?;
    serde_json::from_str(&data).ok()
}

fn write_store(store: &PortalRestoreTokenStore) {
    let path = restore_token_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    match serde_json::to_string_pretty(store) {
        Ok(json) => {
            if let Err(e) = std::fs::write(&path, json) {
                warn!("Failed to write portal restore token store: {}", e);
            }
        }
        Err(e) => {
            warn!("Failed to serialize portal restore token store: {}", e);
        }
    }
}

fn migrate_legacy_token() -> Option<PortalRestoreTokenStore> {
    let legacy_path = legacy_restore_token_path();
    let token = std::fs::read_to_string(&legacy_path)
        .ok()
        .filter(|t| !t.is_empty())?;

    let created_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let mut tokens = HashMap::new();
    tokens.insert(
        "both".to_string(),
        PortalRestoreTokenEntry { token, created_at },
    );

    let store = PortalRestoreTokenStore {
        version: STORE_VERSION,
        tokens,
    };

    write_store(&store);

    if let Err(e) = std::fs::remove_file(&legacy_path) {
        warn!("Failed to remove legacy portal restore token file: {}", e);
    }

    Some(store)
}

fn load_restore_token(source: CaptureSource) -> Option<String> {
    let store = read_store().or_else(migrate_legacy_token)?;

    if store.version != STORE_VERSION {
        return None;
    }

    store
        .tokens
        .get(source_key(source))
        .map(|entry| entry.token.clone())
}

fn save_restore_token(source: CaptureSource, token: &str) {
    let mut store = read_store().unwrap_or(PortalRestoreTokenStore {
        version: STORE_VERSION,
        tokens: HashMap::new(),
    });

    store.version = STORE_VERSION;

    let created_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    store.tokens.insert(
        source_key(source).to_string(),
        PortalRestoreTokenEntry {
            token: token.to_string(),
            created_at,
        },
    );

    write_store(&store);
}

fn invalidate_restore_token(source: CaptureSource) {
    let mut store = match read_store() {
        Some(s) => s,
        None => return,
    };

    store.tokens.remove(source_key(source));
    write_store(&store);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureSource {
    Monitor,
    Window,
    Both,
}

impl CaptureSource {
    fn to_source_type(self) -> BitFlags<SourceType> {
        match self {
            CaptureSource::Monitor => SourceType::Monitor.into(),
            CaptureSource::Window => SourceType::Window.into(),
            CaptureSource::Both => SourceType::Monitor | SourceType::Window,
        }
    }
}

#[derive(Clone)]
pub struct PortalSession {
    pub node_id: u32,
    pub width: u32,
    pub height: u32,
    _keepalive: std::sync::mpsc::Sender<()>,
}

impl PortalSession {
    pub fn create(source: CaptureSource, include_cursor: bool) -> Result<Self> {
        let (result_tx, result_rx) = std::sync::mpsc::channel();
        let (keepalive_tx, keepalive_rx) = std::sync::mpsc::channel::<()>();

        std::thread::spawn(move || {
            futures::executor::block_on(async {
                info!("Creating portal session for {:?}", source);

                let proxy = match Screencast::new().await {
                    Ok(p) => p,
                    Err(e) => {
                        let _ = result_tx.send(Err(Error::Portal(e)));
                        return;
                    }
                };
                debug!("Created screencast proxy");

                let session = match proxy.create_session().await {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = result_tx.send(Err(Error::Portal(e)));
                        return;
                    }
                };
                debug!("Created session");

                let cursor_mode = if include_cursor {
                    CursorMode::Embedded
                } else {
                    CursorMode::Hidden
                };

                let restore_token = load_restore_token(source);
                debug!("Restore token available: {}", restore_token.is_some());

                if let Err(e) = proxy
                    .select_sources(
                        &session,
                        cursor_mode,
                        source.to_source_type(),
                        false,
                        restore_token.as_deref(),
                        PersistMode::Application,
                    )
                    .await
                {
                    let _ = result_tx.send(Err(Error::Portal(e)));
                    return;
                }
                debug!("Selected sources");

                let streams = match proxy.start(&session, None).await {
                    Ok(s) => match s.response() {
                        Ok(r) => r,
                        Err(e) => {
                            invalidate_restore_token(source);
                            let _ = result_tx.send(Err(Error::Portal(e)));
                            return;
                        }
                    },
                    Err(e) => {
                        invalidate_restore_token(source);
                        let _ = result_tx.send(Err(Error::Portal(e)));
                        return;
                    }
                };
                debug!("Started session");

                if let Some(token) = streams.restore_token() {
                    debug!("Saving portal restore token for future sessions");
                    save_restore_token(source, token);
                }

                let stream_list = streams.streams();
                if stream_list.is_empty() {
                    let _ = result_tx.send(Err(Error::NoStreams));
                    return;
                }

                let stream = &stream_list[0];
                let (width, height) = match stream.size() {
                    Some((w, h)) => (w, h),
                    None => {
                        warn!("Portal did not provide stream dimensions, using fallback 1920x1080");
                        (1920, 1080)
                    }
                };

                info!(
                    "Portal session created: node_id={}, size={}x{}",
                    stream.pipe_wire_node_id(),
                    width,
                    height
                );

                let _ = result_tx.send(Ok((
                    stream.pipe_wire_node_id(),
                    width as u32,
                    height as u32,
                )));

                let _ = keepalive_rx.recv();

                drop(session);
                drop(proxy);
            });
        });

        let (node_id, width, height) = result_rx
            .recv()
            .map_err(|_| Error::PipeWire("Portal thread died".to_string()))??;

        Ok(PortalSession {
            node_id,
            width,
            height,
            _keepalive: keepalive_tx,
        })
    }
}
