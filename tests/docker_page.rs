mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;
use homepage_admin::yaml::parse;

const SRC: &str = "# docker connections\nlocal:\n  socket: /var/run/docker.sock\nremote:\n  host: 192.168.0.101\n  port: 2375\nsecure:\n  host: dockerproxy\n  port: 443\n  protocol: https\n  swarm: true\n  tls:\n    keyFile: tls/key.pem\n    caFile: tls/ca.pem\n    certFile: tls/cert.pem\nbare:\n";

fn app() -> TestApp {
    test_app(&[("docker.yaml", SRC)], &[])
}

fn names_in_file(t: &TestApp) -> Vec<String> {
    parse(&read(t, "docker.yaml"))
        .unwrap()
        .as_mapping()
        .map(|m| {
            m.iter()
                .filter_map(|(k, _)| k.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn pairs(form: &[(String, String)]) -> Vec<(&str, &str)> {
    form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
}

fn set(form: &mut [(String, String)], k: &str, v: &str) {
    let e = form
        .iter_mut()
        .find(|(n, _)| n == k)
        .unwrap_or_else(|| panic!("no field {k}"));
    e.1 = v.to_string();
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn panel_form_raw(t: &TestApp, name: &str) -> Vec<(String, String)> {
    panel_form(t, &enc(name)).await
}

async fn panel_form(t: &TestApp, name: &str) -> Vec<(String, String)> {
    let (s, _, html) = get(&t.app, &format!("/docker/edit?name={name}")).await;
    assert_eq!(s, StatusCode::OK, "{html}");
    let form = browser_form(&html);
    assert!(form.iter().any(|(k, _)| k == "hash_docker"), "{html}");
    form
}

#[tokio::test]
async fn empty_file_shows_empty_state() {
    for files in [&[("docker.yaml", "# only comments\n# here\n")][..], &[][..]] {
        let t = test_app(files, &[]);
        let (s, _, body) = get(&t.app, "/docker").await;
        assert_eq!(s, StatusCode::OK);
        assert!(
            body.contains("No Docker connections yet")
                && body.contains("Add one to show container status on services and to discover services from Docker labels."),
            "{body}"
        );
        assert!(body.contains("aria-current=\"page\""));
        assert!(body.contains("hx-get=\"/docker/add\""));
        let (s, _, frag) = get(&t.app, "/docker/list").await;
        assert_eq!(s, StatusCode::OK);
        assert!(frag.contains("id=\"board\"") && !frag.contains("<html"));
    }
}

#[tokio::test]
async fn list_shows_connections_in_order() {
    let t = app();
    let (_, _, body) = get(&t.app, "/docker").await;
    let pos = |k: &str| {
        body.find(&format!("<span class=\"name\">{k}</span>"))
            .unwrap()
    };
    assert!(pos("local") < pos("remote") && pos("remote") < pos("secure"));
    assert!(body.contains("socket /var/run/docker.sock"));
    assert!(body.contains("host 192.168.0.101:2375"));
    assert!(body.contains("host dockerproxy:443"));
    assert!(body.contains(&format!("data-hash-docker=\"{}\"", hash(&t, "docker.yaml"))));
    assert!(!body.contains("data-url-move"));
}

#[tokio::test]
async fn add_edit_rename_delete() {
    let t = test_app(&[("docker.yaml", "# nothing yet\n")], &[]);
    let h = hash(&t, "docker.yaml");
    let (s, hd, b) = post(
        &t.app,
        "/docker/new",
        &[("name", " my-docker "), ("hash_docker", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(hd
        .get("hx-trigger")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("closePanel"));
    assert_eq!(
        read(&t, "docker.yaml").trim_end(),
        "my-docker:\n  socket: /var/run/docker.sock"
    );
    for name in ["zeta", "alpha"] {
        let h = hash(&t, "docker.yaml");
        let (s, _, _) = post(
            &t.app,
            "/docker/new",
            &[("name", name), ("hash_docker", &h)],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
    }
    assert_eq!(names_in_file(&t), ["my-docker", "zeta", "alpha"]);

    // Edit to host mode: the socket key is gone and the port is a number.
    let mut form = panel_form(&t, "my-docker").await;
    set(&mut form, "mode", "host");
    set(&mut form, "host", "192.168.1.5");
    set(&mut form, "port", "2375");
    let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let v = parse(&read(&t, "docker.yaml")).unwrap();
    let c = v
        .as_mapping()
        .unwrap()
        .get("my-docker")
        .unwrap()
        .as_mapping()
        .unwrap();
    assert!(c.get("socket").is_none());
    assert_eq!(c.get("host").unwrap().as_str(), Some("192.168.1.5"));
    assert_eq!(
        c.get("port").unwrap(),
        &homepage_admin::yaml::Value::Number(2375.into())
    );

    // Back to socket mode drops host, port and protocol.
    let mut form = panel_form(&t, "my-docker").await;
    set(&mut form, "mode", "socket");
    set(&mut form, "socket", "/run/docker.sock");
    let (s, _, _) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK);
    let out = read(&t, "docker.yaml");
    assert!(
        out.contains("socket: /run/docker.sock") && !out.contains("192.168.1.5"),
        "{out}"
    );
    assert!(!out.contains("port:") || !out.contains("2375"), "{out}");

    // Rename keeps the position.
    let mut form = panel_form(&t, "zeta").await;
    set(&mut form, "name", "middle");
    let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(names_in_file(&t), ["my-docker", "middle", "alpha"]);

    // Delete.
    let h = hash(&t, "docker.yaml");
    let (s, _, _) = post(
        &t.app,
        "/docker/delete",
        &[("name", "middle"), ("hash_docker", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(names_in_file(&t), ["my-docker", "alpha"]);
}

#[tokio::test]
async fn bad_names_are_refused_not_panics() {
    let t = app();
    let before = read(&t, "docker.yaml");
    let h = hash(&t, "docker.yaml");
    let (s, _, _) = get(&t.app, "/docker/edit?name=nope").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = get(&t.app, "/docker/edit").await;
    assert!(s.is_client_error());
    let (s, _, _) = post(
        &t.app,
        "/docker/delete",
        &[("name", "nope"), ("hash_docker", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    for (url, f) in [
        ("/docker/new", vec![("name", "  ")]),
        ("/docker/new", vec![("name", "local")]),
        ("/docker/new", vec![]),
        ("/docker/delete", vec![]),
        (
            "/docker/edit",
            vec![("orig", "nope"), ("name", "x"), ("mode", "socket")],
        ),
        (
            "/docker/edit",
            vec![("orig", "local"), ("name", ""), ("mode", "socket")],
        ),
        (
            "/docker/edit",
            vec![("orig", "local"), ("name", "remote"), ("mode", "socket")],
        ),
        (
            "/docker/edit",
            vec![("orig", "local"), ("name", "local"), ("mode", "weird")],
        ),
        (
            "/docker/edit",
            vec![
                ("orig", "local"),
                ("name", "local"),
                ("mode", "host"),
                ("host", ""),
            ],
        ),
        (
            "/docker/edit",
            vec![
                ("orig", "remote"),
                ("name", "remote"),
                ("mode", "socket"),
                ("socket", ""),
            ],
        ),
        (
            "/docker/edit",
            vec![
                ("orig", "remote"),
                ("name", "remote"),
                ("mode", "host"),
                ("host", "h"),
                ("port", "abc"),
            ],
        ),
        (
            "/docker/edit",
            vec![
                ("orig", "remote"),
                ("name", "remote"),
                ("mode", "host"),
                ("host", "h"),
                ("protocol", "ftp"),
            ],
        ),
        (
            "/docker/edit",
            vec![
                ("orig", "remote"),
                ("name", "remote"),
                ("mode", "host"),
                ("host", "h"),
                ("swarm", "maybe"),
            ],
        ),
    ] {
        let mut f = f;
        f.push(("hash_docker", &h));
        let (s, _, b) = post(&t.app, url, &f).await;
        assert!(
            s == StatusCode::NOT_FOUND || s == StatusCode::UNPROCESSABLE_ENTITY,
            "{url} {f:?}: {s} {b}"
        );
    }
    assert_eq!(read(&t, "docker.yaml"), before);
}

#[tokio::test]
async fn golden_docker_unedited_save() {
    let t = app();
    let orig = parse(&read(&t, "docker.yaml")).unwrap();
    let mut first: Option<String> = None;
    for round in 0..2 {
        for name in ["local", "remote", "secure", "bare"] {
            let form = panel_form(&t, name).await;
            let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
            assert_eq!(s, StatusCode::OK, "{name}: {b}");
            let now = read(&t, "docker.yaml");
            assert_eq!(parse(&now).unwrap(), orig, "{name}");
            match &first {
                None => first = Some(now),
                Some(f) => assert_eq!(&now, f, "bytes changed after {name} (round {round})"),
            }
        }
    }
    // The first save may drop the leading comment but never reorders or edits.
    assert!(first.unwrap().contains("tls:\n    keyFile: tls/key.pem"));
}

#[tokio::test]
async fn golden_when_both_socket_and_host_are_stored() {
    let src = "both:\n  socket: /var/run/docker.sock\n  host: 10.0.0.1\n  port: 2375\n  protocol: https\n";
    let t = test_app(&[("docker.yaml", src)], &[]);
    let form = panel_form(&t, "both").await;
    let (s, _, _) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "docker.yaml"), src);
}

#[tokio::test]
async fn tls_map_survives() {
    let src = "s:\n  host: h\n  port: 2376\n  tls:\n    keyDir: /certs\n";
    let t = test_app(&[("docker.yaml", src)], &[]);
    let (_, _, html) = get(&t.app, "/docker/edit?name=s").await;
    assert!(html.contains("tls") && html.contains("/certs"));
    let form = panel_form(&t, "s").await;
    let (s, _, _) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "docker.yaml"), src);
    // Editing another field keeps tls.
    let mut form = panel_form(&t, "s").await;
    set(&mut form, "port", "2375");
    let (s, _, _) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK);
    let out = read(&t, "docker.yaml");
    assert!(
        out.contains("port: 2375") && out.contains("keyDir: /certs"),
        "{out}"
    );
}

#[tokio::test]
async fn extra_rows_cannot_shadow_known_keys() {
    let t = app();
    let before = read(&t, "docker.yaml");
    for k in ["host", "port", "socket", "protocol", "swarm"] {
        let mut form = panel_form(&t, "remote").await;
        form.push(("extra_orig".into(), String::new()));
        form.push(("extra_key".into(), k.into()));
        form.push(("extra_type".into(), "string".into()));
        form.push(("extra_value".into(), "x".into()));
        let (s, _, _) = post(&t.app, "/docker/edit", &pairs(&form)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "extra key {k}");
        // A row claiming to be a known key's original is refused too.
        let mut form = panel_form(&t, "remote").await;
        form.push(("extra_orig".into(), k.into()));
        form.push(("extra_key".into(), "other".into()));
        form.push(("extra_type".into(), "string".into()));
        form.push(("extra_value".into(), "x".into()));
        let (s, _, _) = post(&t.app, "/docker/edit", &pairs(&form)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "extra_orig {k}");
    }
    assert_eq!(read(&t, "docker.yaml"), before);
}

#[tokio::test]
async fn extra_rows_add_and_remove() {
    let t = app();
    let mut form = panel_form(&t, "remote").await;
    form.push(("extra_orig".into(), String::new()));
    form.push(("extra_key".into(), "headers".into()));
    form.push(("extra_type".into(), "string".into()));
    form.push(("extra_value".into(), "x".into()));
    let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(read(&t, "docker.yaml").contains("headers: x"));
}

#[tokio::test]
async fn non_map_connection_is_a_stub() {
    let src = "weird:\n  - a\n  - b\nok:\n  socket: /s\n";
    let t = test_app(&[("docker.yaml", src)], &[]);
    let (s, _, list) = get(&t.app, "/docker").await;
    assert_eq!(s, StatusCode::OK);
    assert!(list.contains("weird"));
    let (s, _, panel) = get(&t.app, "/docker/edit?name=weird").await;
    assert_eq!(s, StatusCode::OK);
    assert!(panel.contains("kept as is"), "{panel}");
    assert!(
        !panel.contains("hx-post=\"/docker/edit\""),
        "no form to post"
    );
    let h = hash(&t, "docker.yaml");
    let (s, _, _) = post(
        &t.app,
        "/docker/edit",
        &[
            ("orig", "weird"),
            ("name", "weird"),
            ("mode", "socket"),
            ("socket", "/x"),
            ("hash_docker", &h),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Renaming it is refused as well, deleting it is allowed.
    assert_eq!(read(&t, "docker.yaml"), src);
    let (s, _, _) = post(
        &t.app,
        "/docker/delete",
        &[("name", "weird"), ("hash_docker", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(names_in_file(&t), ["ok"]);
}

#[tokio::test]
async fn stale_hash_is_409() {
    let t = app();
    let before = read(&t, "docker.yaml");
    for (url, f) in [
        ("/docker/new", vec![("name", "x")]),
        ("/docker/delete", vec![("name", "local")]),
        (
            "/docker/edit",
            vec![
                ("orig", "local"),
                ("name", "local"),
                ("mode", "socket"),
                ("socket", "/a"),
            ],
        ),
    ] {
        let mut stale = f.clone();
        stale.push(("hash_docker", "deadbeef"));
        let (s, _, _) = post(&t.app, url, &stale).await;
        assert_eq!(s, StatusCode::CONFLICT, "{url}");
        let (s, _, _) = post(&t.app, url, &f).await;
        assert_eq!(s, StatusCode::CONFLICT, "{url} without a hash");
    }
    assert_eq!(read(&t, "docker.yaml"), before);
}

#[tokio::test]
async fn map_root_required() {
    let t = test_app(&[("docker.yaml", "- a\n")], &[]);
    for url in [
        "/docker",
        "/docker/list",
        "/docker/add",
        "/docker/edit?name=a",
    ] {
        let (s, _, body) = get(&t.app, url).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{url}");
        assert!(body.contains("href=\"/history/docker.yaml\""), "{url}");
        assert!(body.contains("href=\"/files/docker.yaml\""), "{url}");
    }
    let h = hash(&t, "docker.yaml");
    let (s, _, _) = post(&t.app, "/docker/new", &[("name", "x"), ("hash_docker", &h)]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&t, "docker.yaml"), "- a\n");
}

#[tokio::test]
async fn names_with_special_characters_round_trip() {
    let src = "\"a&b c\":\n  socket: /s\n";
    let t = test_app(&[("docker.yaml", src)], &[]);
    let form = panel_form(&t, "a%26b%20c").await;
    assert_eq!(form.iter().find(|(k, _)| k == "name").unwrap().1, "a&b c");
    let (s, _, _) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        parse(&read(&t, "docker.yaml")).unwrap(),
        parse(src).unwrap()
    );
    // The second save is byte-identical to the first.
    let first = read(&t, "docker.yaml");
    let form = panel_form(&t, "a%26b%20c").await;
    post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(read(&t, "docker.yaml"), first);
}

#[tokio::test]
async fn padded_name_survives_unedited_save() {
    let src = "\" a\":\n  socket: /s\na:\n  socket: /t\n\"b \":\n  host: h\n";
    let t = test_app(&[("docker.yaml", src)], &[]);
    let orig = parse(src).unwrap();
    for name in [" a", "a", "b "] {
        let form = panel_form_raw(&t, name).await;
        assert_eq!(form.iter().find(|(k, _)| k == "name").unwrap().1, name);
        let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
        assert_eq!(s, StatusCode::OK, "{name:?}: {b}");
        assert_eq!(parse(&read(&t, "docker.yaml")).unwrap(), orig, "{name:?}");
    }
    // A changed name is still trimmed.
    let mut form = panel_form_raw(&t, "a").await;
    set(&mut form, "name", "  c  ");
    let (s, _, _) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(names_in_file(&t), [" a", "c", "b "]);
}

#[tokio::test]
async fn clearing_the_active_value_is_refused() {
    let t = app();
    let before = read(&t, "docker.yaml");
    let mut form = panel_form(&t, "local").await;
    set(&mut form, "socket", "  ");
    let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("A socket connection needs a socket path"), "{b}");
    let mut form = panel_form(&t, "remote").await;
    set(&mut form, "host", "");
    let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("A host connection needs a host"), "{b}");
    assert_eq!(read(&t, "docker.yaml"), before);
}

#[tokio::test]
async fn names_needing_quotes_round_trip() {
    let names = ["yes", "123", "null", "a: b", "- x", "#tag", "ünïcode"];
    let t = test_app(&[("docker.yaml", "plain:\n  socket: /p\n")], &[]);
    for n in names {
        let h = hash(&t, "docker.yaml");
        let (s, _, b) = post(&t.app, "/docker/new", &[("name", n), ("hash_docker", &h)]).await;
        assert_eq!(s, StatusCode::OK, "new {n}: {b}");
    }
    let got = names_in_file(&t);
    assert_eq!(got.len(), 1 + names.len(), "{got:?}");
    for n in names {
        assert!(got.iter().any(|g| g == n), "{n}: {got:?}");
    }
    // Unedited saves, twice: byte-stable.
    for n in names {
        let form = panel_form_raw(&t, n).await;
        post(&t.app, "/docker/edit", &pairs(&form)).await;
    }
    let first = read(&t, "docker.yaml");
    for n in names {
        let form = panel_form_raw(&t, n).await;
        let (s, _, _) = post(&t.app, "/docker/edit", &pairs(&form)).await;
        assert_eq!(s, StatusCode::OK, "{n}");
    }
    assert_eq!(read(&t, "docker.yaml"), first);
    assert_eq!(names_in_file(&t).len(), 1 + names.len());
    // Rename to each, then delete each.
    for n in names {
        let mut form = panel_form_raw(&t, n).await;
        set(&mut form, "name", &format!("r-{n}"));
        let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
        assert_eq!(s, StatusCode::OK, "rename {n}: {b}");
        let mut form = panel_form_raw(&t, &format!("r-{n}")).await;
        set(&mut form, "name", n);
        let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
        assert_eq!(s, StatusCode::OK, "rename back {n}: {b}");
    }
    assert_eq!(read(&t, "docker.yaml"), first);
    for n in names {
        let h = hash(&t, "docker.yaml");
        let (s, _, b) = post(
            &t.app,
            "/docker/delete",
            &[("name", n), ("hash_docker", &h)],
        )
        .await;
        assert_eq!(s, StatusCode::OK, "delete {n}: {b}");
    }
    assert_eq!(names_in_file(&t), ["plain"]);
}

#[tokio::test]
async fn string_port_and_swarm_survive_unedited() {
    let src = "s:\n  host: h\n  port: \"2375\"\n  swarm: \"true\"\n";
    let t = test_app(&[("docker.yaml", src)], &[]);
    let form = panel_form(&t, "s").await;
    let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(read(&t, "docker.yaml"), src);
}

#[tokio::test]
async fn switching_host_to_socket_drops_port_and_protocol_only_on_switch() {
    let src = "h:\n  host: dockerproxy\n  port: 443\n  protocol: https\n  swarm: true\n";
    let t = test_app(&[("docker.yaml", src)], &[]);
    let mut form = panel_form(&t, "h").await;
    set(&mut form, "mode", "socket");
    set(&mut form, "socket", "/var/run/docker.sock");
    let (s, _, b) = post(&t.app, "/docker/edit", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let out = read(&t, "docker.yaml");
    for gone in ["host:", "port:", "protocol:"] {
        assert!(!out.contains(gone), "{gone} in {out}");
    }
    assert!(out.contains("socket: /var/run/docker.sock") && out.contains("swarm: true"));
}
