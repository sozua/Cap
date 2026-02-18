use ashpd::desktop::screencast::Screencast;
use tracing::debug;

pub fn has_permission() -> bool {
    true
}

pub fn request_permission() {
    debug!("On Linux, screen capture permissions are handled per-session via XDG Desktop Portal");
}

pub async fn check_portal_available() -> bool {
    Screencast::new().await.is_ok()
}
