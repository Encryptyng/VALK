//! Optional counters. Never include a profile name, a hardware ID or a server address.
use super::*;
use valkyria_auth::live_oauth::{HttpRequest, HttpTransport};

fn post(payload: serde_json::Value) {
    if let Ok(request) = HttpRequest::post_json("https://valkclient.com/valk/v1/event", &payload) {
        let _ = CurlHttpTransport::new(4).execute(&request);
    }
}

pub(super) fn outcome(enabled: bool, success: bool) {
    if enabled {
        let _ = thread::Builder::new()
            .name("launch-count".into())
            .spawn(move || {
                post(
                    serde_json::json!({"event": if success {"started"} else {"failed"},
                "version":env!("CARGO_PKG_VERSION")}),
                );
            });
    }
}

// Estimate activity by counting pulses in a completed UTC minute. The body
// is identical for every player. Never create an installation or session ID.
pub(super) struct Online {
    _stop: mpsc::Sender<()>,
}
impl Online {
    pub fn start() -> Option<Self> {
        let (stop, rx) = mpsc::channel();
        thread::Builder::new()
            .name("valk-online".into())
            .spawn(move || {
                loop {
                    let sent = Instant::now();
                    post(serde_json::json!({"event":"online"}));
                    let delay = Duration::from_secs(60).saturating_sub(sent.elapsed());
                    if !matches!(rx.recv_timeout(delay), Err(mpsc::RecvTimeoutError::Timeout)) {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { _stop: stop })
    }
}
