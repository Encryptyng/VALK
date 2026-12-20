//! Microsoft device flow and optional one-shot Azure redirect. No local UI server.
use super::*;

// Keep server bodies, tokens and redirect URLs out of launcher logs and notifications.
fn message(error: valkyria_auth::live_oauth::LiveAuthError) -> String {
    use valkyria_auth::live_oauth::LiveAuthError::*;
    match error {
        NoMinecraftProfile => {
            "No Minecraft Java profile found. Sign in with an account that owns Java Edition."
        }
        DeviceCodeExpired | AuthorizationDeclined => {
            "Microsoft sign-in expired or was declined. Try again."
        }
        Transport(_) => "Could not reach Microsoft. Check your connection and try again.",
        Xsts(_) => "Xbox could not authorize this profile. Check your Xbox account settings.",
        HttpStatus { status: 403, .. } => {
            "Minecraft rejected this app or account. Check the Microsoft app registration."
        }
        _ => "Microsoft sign-in failed. Please sign in again.",
    }
    .to_owned()
}

enum Event {
    Prompt(String, String, Instant),
    CheckingProfile,
    Finished(Outcome<MinecraftAccount>),
}
pub(super) struct Login {
    events: mpsc::Receiver<Event>,
    cancelled: Arc<AtomicBool>,
    pub code: String,
    pub url: String,
    pub refreshing: bool,
    pub checking_profile: bool,
    pub expires: Option<Instant>,
}
impl Drop for Login {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}
impl Login {
    fn spawn(
        refreshing: bool,
        work: impl FnOnce(&mpsc::Sender<Event>, &AtomicBool) -> Outcome<MinecraftAccount>
        + Send
        + 'static,
    ) -> Self {
        let (tx, events) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        thread::spawn(move || {
            let result = work(&tx, &flag);
            let _ = tx.send(Event::Finished(result));
        });
        Self {
            events,
            cancelled,
            code: String::new(),
            url: String::new(),
            refreshing,
            checking_profile: false,
            expires: None,
        }
    }
    pub fn refresh(acct: MinecraftAccount) -> Self {
        Self::spawn(true, move |_, _| {
            LiveAuthClient::for_provider(&acct.provider, CurlHttpTransport::default())
                .refresh_account_at(&acct, valkyria_auth::live_oauth::current_unix_timestamp())
                .map_err(message)
        })
    }
    pub fn sign_in(azure: Option<String>) -> Self {
        Self::spawn(false, move |tx, cancel| {
            if let Some(id) = azure {
                return redirect(&id, tx, cancel);
            }
            let client = LiveAuthClient::live_connect(CurlHttpTransport::default());
            let device = client.start_device_code_flow().map_err(message)?;
            let deadline = Instant::now() + Duration::from_secs(device.expires_in);
            tx.send(Event::Prompt(
                device.verification_uri,
                device.user_code,
                deadline,
            ))
            .map_err(|_| "Cancelled")?;
            let mut interval = device.interval.max(3);
            while Instant::now() < deadline {
                thread::sleep(Duration::from_secs(interval));
                if cancel.load(Ordering::Relaxed) {
                    return Err("Cancelled".into());
                }
                match client
                    .poll_device_token_once(&device.device_code)
                    .map_err(message)?
                {
                    DeviceTokenPollOutcome::Pending => (),
                    DeviceTokenPollOutcome::SlowDown => interval = interval.saturating_add(5),
                    DeviceTokenPollOutcome::Authorized(t) => {
                        tx.send(Event::CheckingProfile).map_err(|_| "Cancelled")?;
                        return client.complete_minecraft_auth(&t).map_err(message);
                    }
                }
            }
            Err("Microsoft sign-in expired. Try again.".into())
        })
    }
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Outcome<MinecraftAccount>> {
        match self.events.try_recv() {
            Ok(Event::Finished(result)) => Some(result),
            Ok(Event::CheckingProfile) => {
                self.checking_profile = true;
                self.code.clear();
                self.url.clear();
                self.expires = None;
                None
            }
            Ok(Event::Prompt(url, code, deadline)) => {
                self.expires = Some(deadline);
                self.url = url;
                self.code = code;
                ctx.open_url(egui::OpenUrl::new_tab(&self.url));
                None
            }
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Sign-in interrupted.".into())),
            Err(_) => None,
        }
    }
}

fn url_decode_component(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let h1 = (bytes[i + 1] as char).to_digit(16);
                let h2 = (bytes[i + 2] as char).to_digit(16);
                if let (Some(a), Some(b)) = (h1, h2) {
                    out.push(((a << 4) | b) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query_string(qs: &str) -> Vec<(String, String)> {
    qs.split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((k, v)) => (url_decode_component(k), url_decode_component(v)),
            None => (url_decode_component(pair), String::new()),
        })
        .collect()
}

fn redirect(id: &str, tx: &mpsc::Sender<Event>, cancel: &AtomicBool) -> Outcome<MinecraftAccount> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let uri = format!(
        "http://{}/callback",
        listener.local_addr().map_err(|e| e.to_string())?
    );
    let pkce = PkceChallenge::generate();
    let url = pkce.build_azure_authorize_url(id, &uri, None);
    let deadline = Instant::now() + Duration::from_secs(300);
    tx.send(Event::Prompt(url, String::new(), deadline))
        .map_err(|_| "Cancelled")?;
    while !cancel.load(Ordering::Relaxed) && Instant::now() < deadline {
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut line = String::new();
        if BufReader::new((&stream).take(16384))
            .read_line(&mut line)
            .is_err()
        {
            continue;
        }
        let Some(q) = line
            .strip_prefix("GET /callback?")
            .and_then(|s| s.split_once(' '))
            .map(|(q, _)| parse_query_string(q))
        else {
            continue;
        };
        let get = |key: &str| q.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        if get("state") != Some(pkce.state.as_str()) {
            continue;
        }
        let _=stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nConnection: close\r\nCache-Control: no-store\r\n\r\nReturn to the launcher to finish signing in.");
        drop(stream);
        drop(listener);
        let code = get("code").ok_or("Microsoft sign-in was cancelled.")?;
        tx.send(Event::CheckingProfile).map_err(|_| "Cancelled")?;
        let client = LiveAuthClient::new(id.to_owned(), CurlHttpTransport::default());
        return client
            .exchange_azure_auth_code(code, &uri, &pkce.verifier)
            .and_then(|t| client.complete_minecraft_auth(&t))
            .map_err(message);
    }
    Err("Sign-in expired.".into())
}

#[test]
fn callback_query_preserves_escaped_characters() {
    assert_eq!(
        parse_query_string("code=M.C500_abc%2Bdef%3D1&state=ab")[0].1,
        "M.C500_abc+def=1"
    );
}

#[test]
fn confirmation_retires_device_prompt_and_cancellation_drops_the_job() {
    let (sender, events) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut login = Login {
        events,
        cancelled: Arc::clone(&cancelled),
        code: "EXAMPLE".into(),
        url: "https://example.invalid/".into(),
        refreshing: false,
        checking_profile: false,
        expires: Some(Instant::now() + Duration::from_secs(30)),
    };
    sender.send(Event::CheckingProfile).unwrap();
    assert!(login.poll(&egui::Context::default()).is_none());
    assert!(login.checking_profile);
    assert!(login.code.is_empty() && login.url.is_empty() && login.expires.is_none());
    drop(login);
    assert!(cancelled.load(Ordering::Relaxed));
}
