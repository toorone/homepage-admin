use homepage_admin::healthcheck::{probe, target};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::process::Command;

/// A one-shot server answering with `status_line`; returns its address.
fn serve_once(status_line: &'static str) -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for _ in 0..4 {
            let Ok((mut s, _)) = l.accept() else { return };
            let mut buf = [0u8; 512];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let ok = req.starts_with("GET /healthz HTTP/1.1\r\n");
            let reply = if ok {
                format!("{status_line}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            } else {
                "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n".to_string()
            };
            let _ = s.write_all(reply.as_bytes());
        }
    });
    addr
}

#[test]
fn unspecified_bind_probes_loopback() {
    assert_eq!(
        target("0.0.0.0:3001").unwrap().to_string(),
        "127.0.0.1:3001"
    );
    assert_eq!(target("[::]:3001").unwrap().to_string(), "[::1]:3001");
    assert_eq!(target("127.0.0.1:9").unwrap().to_string(), "127.0.0.1:9");
    assert_eq!(
        target("192.168.1.20:3001").unwrap().to_string(),
        "192.168.1.20:3001"
    );
    assert!(target("nonsense").is_err());
}

#[test]
fn probe_is_true_only_for_200() {
    assert!(probe(serve_once("HTTP/1.1 200 OK")));
    assert!(!probe(serve_once("HTTP/1.1 500 Internal Server Error")));
    assert!(!probe(serve_once("HTTP/1.1 403 Forbidden")));
}

#[test]
fn probe_is_false_when_nothing_listens() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    drop(l);
    assert!(!probe(addr));
}

fn run_flag(bind: Option<&str>) -> i32 {
    let mut c = Command::new(env!("CARGO_BIN_EXE_homepage-admin"));
    c.arg("--healthcheck").env_clear();
    if let Some(b) = bind {
        c.env("BIND", b);
    }
    c.status().unwrap().code().unwrap()
}

#[test]
fn flag_exits_0_when_healthy_and_1_otherwise_with_no_other_env() {
    // No CONFIG_DIR, ALLOWED_HOSTS, ... are set: the flag must not need them.
    let ok = serve_once("HTTP/1.1 200 OK");
    assert_eq!(run_flag(Some(&ok.to_string())), 0);
    let bad = serve_once("HTTP/1.1 503 Service Unavailable");
    assert_eq!(run_flag(Some(&bad.to_string())), 1);
    assert_eq!(run_flag(Some("not an address")), 1);
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed = l.local_addr().unwrap();
    drop(l);
    assert_eq!(run_flag(Some(&closed.to_string())), 1);
}

#[test]
fn version_flag_prints_name_and_version_and_exits_0_with_no_env() {
    let out = Command::new(env!("CARGO_BIN_EXE_homepage-admin"))
        .arg("--version")
        .env_clear()
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("homepage-admin {}\n", env!("CARGO_PKG_VERSION"))
    );
}
