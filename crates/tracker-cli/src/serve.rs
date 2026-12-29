//! Tiny local HTTP server for live-reloading the dashboard.
//!
//! In watch mode the CLI regenerates the dashboard on archive changes. With
//! `--serve`, the same process also listens on a local address, serves the
//! current HTML at `/`, and exposes the current generation at `/version`.
//! The generated page polls `/version` and reloads itself as soon as a new
//! dashboard has been published.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};

struct Page {
    html: Arc<String>,
    version: String,
}

/// Shared state between the builder/watch loop and HTTP request handlers.
struct State {
    /// Process-specific prefix so a restarted server never reuses an old
    /// version string (an already-open page detects the restart and reloads).
    base: u128,
    seq: AtomicU64,
    page: Mutex<Page>,
}

/// Running local web server bound to a socket.
pub struct LiveReload {
    addr: SocketAddr,
    state: Arc<State>,
}

impl LiveReload {
    /// Bind `addr` (e.g. `127.0.0.1:8787`) and start accepting connections on
    /// a background thread. Port `0` picks an ephemeral port.
    pub fn start(addr: &str) -> Result<Self> {
        let listener = TcpListener::bind(addr)
            .with_context(|| format!("bind live-reload server on {addr}"))?;
        let addr = listener
            .local_addr()
            .context("read live-reload server address")?;
        let state = Arc::new(State {
            base: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0),
            seq: AtomicU64::new(0),
            page: Mutex::new(Page {
                html: Arc::new(String::new()),
                version: String::new(),
            }),
        });
        let thread_state = Arc::clone(&state);
        std::thread::Builder::new()
            .name("live-reload".into())
            .spawn(move || accept_loop(listener, thread_state))
            .context("spawn live-reload server thread")?;
        Ok(Self { addr, state })
    }

    /// URL to open in a browser (or embed in the page for `/version` polls).
    /// Wildcard bind addresses are reported as loopback.
    pub fn url(&self) -> String {
        let mut addr = self.addr;
        if addr.ip().is_unspecified() {
            let loopback: IpAddr = if addr.is_ipv4() {
                IpAddr::V4(Ipv4Addr::LOCALHOST)
            } else {
                IpAddr::V6(Ipv6Addr::LOCALHOST)
            };
            addr.set_ip(loopback);
        }
        format!("http://{addr}")
    }

    /// Allocate the version string for the next rendered dashboard.
    pub fn next_version(&self) -> String {
        format!(
            "{}-{}",
            self.state.base,
            self.state.seq.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// Make `html` the current page, tagged with `version`.
    pub fn publish(&self, version: &str, html: &str) {
        if let Ok(mut page) = self.state.page.lock() {
            page.version = version.to_string();
            page.html = Arc::new(html.to_string());
        }
    }
}

impl State {
    /// Cheap snapshot of the current HTML (shares the buffer instead of copying).
    fn html(&self) -> Arc<String> {
        match self.page.lock() {
            Ok(page) => Arc::clone(&page.html),
            Err(_) => Arc::new(String::new()),
        }
    }

    /// Current generation string; does not copy the dashboard HTML.
    fn version(&self) -> String {
        match self.page.lock() {
            Ok(page) => page.version.clone(),
            Err(_) => String::new(),
        }
    }
}

fn accept_loop(listener: TcpListener, state: Arc<State>) {
    for incoming in listener.incoming() {
        let Ok(stream) = incoming else { continue };
        let state = Arc::clone(&state);
        std::thread::spawn(move || handle_connection(stream, &state));
    }
}

fn handle_connection(mut stream: TcpStream, state: &State) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut buf = [0u8; 4096];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    if n == 0 {
        return;
    }
    let request = String::from_utf8_lossy(&buf[..n]);
    let mut parts = request.lines().next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split(['?', '#']).next().unwrap_or("/");
    let is_head = method == "HEAD";

    let (status, content_type, body) = match (method, path) {
        ("GET" | "HEAD", "/") | ("GET" | "HEAD", "/index.html") => {
            let html = state.html();
            if html.is_empty() {
                (
                    "503 Service Unavailable",
                    "text/plain; charset=utf-8",
                    Arc::new("dashboard not generated yet".to_string()),
                )
            } else {
                ("200 OK", "text/html; charset=utf-8", html)
            }
        }
        ("GET" | "HEAD", "/version") => (
            "200 OK",
            "text/plain; charset=utf-8",
            Arc::new(state.version()),
        ),
        ("OPTIONS", _) => ("204 No Content", "text/plain", Arc::new(String::new())),
        _ => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            Arc::new("not found".to_string()),
        ),
    };

    let headers = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\
         \r\n",
        body.len()
    );
    let _ = stream.write_all(headers.as_bytes());
    if !is_head {
        let _ = stream.write_all(body.as_bytes());
    }
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(addr: SocketAddr, path: &str) -> String {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
            .unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn serves_html_and_version() {
        let live = LiveReload::start("127.0.0.1:0").unwrap();
        let addr = live.addr;
        assert!(get(addr, "/version").contains("200 OK"));

        let version = live.next_version();
        live.publish(&version, "<html>ok</html>");
        let page = get(addr, "/");
        assert!(page.contains("200 OK"));
        assert!(page.contains("Cache-Control: no-store"));
        assert!(page.contains("<html>ok</html>"));
        let ver = get(addr, "/version");
        assert!(ver.ends_with(&version));
        assert!(get(addr, "/nope").contains("404 Not Found"));
        assert!(live.url().starts_with("http://127.0.0.1:"));
    }

    #[test]
    fn versions_change_between_renders() {
        let live = LiveReload::start("127.0.0.1:0").unwrap();
        let a = live.next_version();
        let b = live.next_version();
        assert_ne!(a, b);
    }
}
