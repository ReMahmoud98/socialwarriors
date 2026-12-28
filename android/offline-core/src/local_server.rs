//! Loopback-only HTTP transport for the original Flash client's URLLoader requests.
//!
//! The game client still speaks its historical HTTP endpoint format, so a local
//! listener is the compatibility boundary between Ruffle and the Rust game core.
//! The listener binds to 127.0.0.1 only, serves no external hosts, and never makes
//! outbound requests. The Android host must not expose this port to the LAN.

use crate::local_api::{ApiResponse, OfflineApi};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
const MAX_ACTIVE_CONNECTIONS: usize = 64;
const IO_TIMEOUT: Duration = Duration::from_secs(12);

pub struct LoopbackServer {
    address: SocketAddr,
    session_key: String,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl LoopbackServer {
    /// Start on an automatically selected local port.
    pub fn start(api: Arc<OfflineApi>) -> Result<Self, String> {
        let listener = TcpListener::bind(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            0,
        ))
        .map_err(|error| format!("Could not bind local game API: {error}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| format!("Could not configure local game API: {error}"))?;

        let address = listener
            .local_addr()
            .map_err(|error| format!("Could not read local game API address: {error}"))?;
        let session_key = api.session_key().to_owned();
        if !address.ip().is_loopback() {
            return Err("Offline game API must bind to loopback only".to_owned());
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop);
        let active = Arc::new(AtomicUsize::new(0));
        let worker = thread::Builder::new()
            .name("socialwars-local-api".to_owned())
            .spawn(move || {
                while !stop_worker.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, peer)) => {
                            if !peer.ip().is_loopback() {
                                let _ = stream.shutdown(Shutdown::Both);
                                continue;
                            }

                            // Apply back-pressure instead of returning 503 to Ruffle's
                            // parallel sprite loader. The accepted socket is held while
                            // workers finish, and additional connections remain in the
                            // operating-system accept backlog.
                            while active.load(Ordering::Acquire) >= MAX_ACTIVE_CONNECTIONS
                                && !stop_worker.load(Ordering::Acquire)
                            {
                                thread::sleep(Duration::from_millis(2));
                            }
                            if stop_worker.load(Ordering::Acquire) {
                                let _ = stream.shutdown(Shutdown::Both);
                                break;
                            }
                            active.fetch_add(1, Ordering::AcqRel);

                            let api = Arc::clone(&api);
                            let active_for_thread = Arc::clone(&active);
                            let active_for_error = Arc::clone(&active);
                            if thread::Builder::new()
                                .name("socialwars-local-request".to_owned())
                                .spawn(move || {
                                    let _guard = ActiveConnectionGuard(active_for_thread);
                                    serve_connection(stream, &api);
                                })
                                .is_err()
                            {
                                // A failed thread spawn drops the closure before its guard
                                // can be constructed, so release the reserved slot here.
                                active_for_error.fetch_sub(1, Ordering::AcqRel);
                            }
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(8));
                        }
                        Err(_) => thread::sleep(Duration::from_millis(25)),
                    }
                }
            })
            .map_err(|error| format!("Could not start local game API thread: {error}"))?;

        Ok(Self {
            address,
            session_key,
            stop,
            worker: Some(worker),
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.address.port())
    }

    /// URL for the original bootstrap SWF, with all game endpoints remaining on
    /// the same loopback origin. No Facebook token or external service URL is used.
    pub fn bootstrap_url(&self, local_profile_id: &str) -> Result<String, String> {
        if local_profile_id.is_empty()
            || !local_profile_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            return Err("Invalid local profile ID for FlashVars".to_owned());
        }
        let base = self.base_url();
        Ok(format!(
            "{base}/static/socialwars/flash/SWLoader.swf?swftoload={base}/static/socialwars/flash/Basesec_1.5.4.swf&spdebug=notnull&staticUrl={base}/static/socialwars/&dynamicUrl={base}/dynamic/menvswomen/srvsexwars/&skiphash12341=notnull&fb_sig_user={local_profile_id}&user_key={}&language=en&sex=m&lastLoggedIn=0&dailyBonus=0&friendsInfo=%5B%5D&serverTime={}&forceSyncError=0&forceAttackReload=0&forceQuestReload=0",
            self.session_key,
            unix_time_now()
        ))
    }
}

impl Drop for LoopbackServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wake the non-blocking accept loop promptly so the thread can exit.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(100));
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct ActiveConnectionGuard(Arc<AtomicUsize>);

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn serve_connection(mut stream: TcpStream, api: &OfflineApi) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let cloned = match stream.try_clone() {
        Ok(cloned) => cloned,
        Err(_) => return,
    };
    let mut reader = BufReader::new(cloned);
    let mut request_line = String::new();
    if read_line_limited(&mut reader, &mut request_line, 4096).is_err() {
        return;
    }
    let mut request_parts = request_line.split_whitespace();
    let method = request_parts.next().unwrap_or_default();
    let path = request_parts.next().unwrap_or_default();
    let version = request_parts.next().unwrap_or_default();
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains("://")
        || !(version == "HTTP/1.0" || version == "HTTP/1.1")
    {
        write_response(
            stream,
            ApiResponse {
                status: 400,
                content_type: "text/plain; charset=utf-8",
                body: b"Malformed HTTP request line".to_vec(),
            },
            false,
        );
        return;
    }

    let mut header_bytes = request_line.len();
    let mut content_length = 0usize;
    let mut saw_content_length = false;
    let mut transfer_encoding = false;
    loop {
        let mut line = String::new();
        match read_line_limited(&mut reader, &mut line, MAX_HEADER_BYTES) {
            Ok(()) => {}
            Err(_) => return,
        }
        header_bytes = header_bytes.saturating_add(line.len());
        if header_bytes > MAX_HEADER_BYTES {
            write_response(
                stream,
                ApiResponse {
                    status: 431,
                    content_type: "text/plain; charset=utf-8",
                    body: b"Request headers are too large".to_vec(),
                },
                false,
            );
            return;
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            if name == "content-length" {
                let parsed = value.parse::<usize>();
                if saw_content_length {
                    write_response(
                        stream,
                        ApiResponse {
                            status: 400,
                            content_type: "text/plain; charset=utf-8",
                            body: b"Duplicate Content-Length header".to_vec(),
                        },
                        false,
                    );
                    return;
                }
                saw_content_length = true;
                content_length = match parsed {
                    Ok(length) if length <= MAX_BODY_BYTES => length,
                    _ => {
                        write_response(
                            stream,
                            ApiResponse {
                                status: 413,
                                content_type: "text/plain; charset=utf-8",
                                body: b"Request body is too large or invalid".to_vec(),
                            },
                            false,
                        );
                        return;
                    }
                };
            } else if name == "transfer-encoding" && !value.is_empty() {
                transfer_encoding = true;
            }
        }
    }

    if transfer_encoding {
        write_response(
            stream,
            ApiResponse {
                status: 501,
                content_type: "text/plain; charset=utf-8",
                body: b"Transfer-Encoding request bodies are not supported".to_vec(),
            },
            false,
        );
        return;
    }

    let mut body = vec![0_u8; content_length];
    if reader.read_exact(&mut body).is_err() {
        write_response(
            stream,
            ApiResponse {
                status: 400,
                content_type: "text/plain; charset=utf-8",
                body: b"Request body was truncated".to_vec(),
            },
            false,
        );
        return;
    }

    let head_only = method.eq_ignore_ascii_case("HEAD");
    let route = path.split(['?', '#']).next().unwrap_or(path);
    let response = api.dispatch(method, path, &body, unix_time_now());
    // Do not log query parameters: FlashVars include the private per-session key.
    log::info!(
        "SocialWars local API: {} {} -> {} ({} bytes)",
        method,
        route,
        response.status,
        response.body.len()
    );
    write_response(stream, response, head_only);
}

fn read_line_limited<R: BufRead>(reader: &mut R, output: &mut String, limit: usize) -> std::io::Result<()> {
    output.clear();
    let mut bytes = Vec::new();
    let count = (&mut *reader).take((limit + 1) as u64).read_until(b'\n', &mut bytes)?;
    if count == 0 || count > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "HTTP line is empty or too long",
        ));
    }
    *output = String::from_utf8(bytes)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "HTTP header is not UTF-8"))?;
    Ok(())
}

fn write_response(mut stream: TcpStream, response: ApiResponse, head_only: bool) {
    let reason = match response.status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        response.status,
        reason,
        response.content_type,
        response.body.len()
    );
    if stream.write_all(header.as_bytes()).is_ok() && !head_only {
        let _ = stream.write_all(&response.body);
    }
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Both);
}

fn unix_time_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}
