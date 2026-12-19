//! `homepage-admin --healthcheck`: the container HEALTHCHECK.
//!
//! The image has no shell or curl, so the binary probes itself: it connects to
//! `BIND` (the loopback address when bound to all interfaces), sends
//! `GET /healthz` and reports whether the answer was `200`. Plain std, no
//! configuration, no other environment variable.

use crate::config::DEFAULT_BIND;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(2);

/// Where to probe for a given `BIND` value: an unspecified address means "this machine".
pub fn target(bind: &str) -> Result<SocketAddr, String> {
    let mut addr: SocketAddr = bind
        .trim()
        .parse()
        .map_err(|_| format!("BIND must be a socket address like 0.0.0.0:3001, got {bind:?}"))?;
    if addr.ip().is_unspecified() {
        addr.set_ip(match addr.ip() {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        });
    }
    Ok(addr)
}

/// True when `GET /healthz` at `addr` answers 200 within the timeouts.
pub fn probe(addr: SocketAddr) -> bool {
    let go = || -> std::io::Result<bool> {
        let mut s = TcpStream::connect_timeout(&addr, TIMEOUT)?;
        s.set_read_timeout(Some(TIMEOUT))?;
        s.set_write_timeout(Some(TIMEOUT))?;
        s.write_all(
            format!("GET /healthz HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )?;
        // The status line is all that is needed.
        let mut buf = [0u8; 64];
        let mut got = 0;
        while got < buf.len() && !buf[..got].contains(&b'\n') {
            match s.read(&mut buf[got..])? {
                0 => break,
                n => got += n,
            }
        }
        let line = String::from_utf8_lossy(&buf[..got]);
        let mut parts = line.split_whitespace();
        Ok(matches!(
            (parts.next(), parts.next()),
            (Some(v), Some("200")) if v.starts_with("HTTP/1.")
        ))
    };
    go().unwrap_or(false)
}

/// Process exit code: 0 healthy, 1 not.
pub fn run() -> i32 {
    let bind = std::env::var_os("BIND")
        .and_then(|v| v.into_string().ok())
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_BIND.to_string());
    match target(&bind) {
        Ok(addr) if probe(addr) => 0,
        Ok(addr) => {
            eprintln!("unhealthy: no 200 from http://{addr}/healthz");
            1
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
