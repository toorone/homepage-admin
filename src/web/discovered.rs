//! Services Homepage finds through Docker labels, fetched from its own
//! `/api/services` and shown read-only. The response is untrusted: only the
//! group name, service name, href and icon are read, nothing is logged from it,
//! and any failure just means "nothing found".

use crate::model::services::{Item, ServicesDoc};
use serde_json::Value as Json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TOTAL_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_TTL: Duration = Duration::from_secs(60);
const MAX_BODY: usize = 2 * 1024 * 1024;
const MAX_DEPTH: usize = 8;
const MAX_ENTRIES: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub struct Discovered {
    pub group: String,
    pub name: String,
    pub href: String,
    pub icon_url: String,
}

pub struct Cache {
    url: Option<String>,
    ttl: Duration,
    client: Option<reqwest::Client>,
    /// Everything the API returned, with the time it was fetched.
    last: Mutex<Option<(Instant, Vec<Discovered>)>>,
    /// Serialises fetches so concurrent page loads hit Homepage once.
    fetching: tokio::sync::Mutex<()>,
    /// Set while a background refresh runs, so at most one is in flight.
    refreshing: AtomicBool,
}

impl Cache {
    pub fn new(homepage_url: Option<String>) -> Cache {
        Cache::with_ttl(homepage_url, DEFAULT_TTL)
    }

    pub fn with_ttl(homepage_url: Option<String>, ttl: Duration) -> Cache {
        let url = homepage_url
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .filter(|u| !u.is_empty());
        let client = url.as_ref().and_then(|_| {
            reqwest::Client::builder()
                .timeout(TOTAL_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .build()
                .ok()
        });
        Cache {
            url,
            ttl,
            client,
            last: Mutex::new(None),
            fetching: tokio::sync::Mutex::new(()),
            refreshing: AtomicBool::new(false),
        }
    }

    fn fresh(&self) -> Option<Vec<Discovered>> {
        let g = self.last.lock().unwrap_or_else(|e| e.into_inner());
        match &*g {
            Some((at, all)) if at.elapsed() < self.ttl => Some(all.clone()),
            _ => None,
        }
    }

    /// Discovered services missing from `doc`, fetching at most once per TTL.
    pub async fn get(&self, doc: &ServicesDoc) -> Vec<Discovered> {
        let (Some(url), Some(client)) = (&self.url, &self.client) else {
            return Vec::new();
        };
        if let Some(all) = self.fresh() {
            return not_in_file(all, doc);
        }
        let _turn = self.fetching.lock().await;
        if let Some(all) = self.fresh() {
            return not_in_file(all, doc);
        }
        let all = fetch(client, url).await.unwrap_or_default();
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), all.clone()));
        not_in_file(all, doc)
    }

    /// Start a background fetch when the cache is stale or was never filled.
    /// Returns at once; at most one fetch runs at a time.
    pub fn refresh_if_stale(self: &Arc<Self>) {
        if self.url.is_none() || self.client.is_none() || self.fresh().is_some() {
            return;
        }
        if self
            .refreshing
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let me = Arc::clone(self);
        tokio::spawn(async move {
            me.fill().await;
            me.refreshing.store(false, Ordering::Release);
        });
    }

    async fn fill(&self) {
        let (Some(url), Some(client)) = (&self.url, &self.client) else {
            return;
        };
        let _turn = self.fetching.lock().await;
        if self.fresh().is_some() {
            return;
        }
        let all = fetch(client, url).await.unwrap_or_default();
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), all));
    }

    /// The last fetched value (even if stale), never fetching.
    pub fn peek(&self, doc: &ServicesDoc) -> Vec<Discovered> {
        let g = self.last.lock().unwrap_or_else(|e| e.into_inner());
        match &*g {
            Some((_, all)) => not_in_file(all.clone(), doc),
            None => Vec::new(),
        }
    }
}

async fn fetch(client: &reqwest::Client, url: &str) -> Option<Vec<Discovered>> {
    let mut resp = client
        .get(format!("{url}/api/services"))
        .send()
        .await
        .map_err(|_| tracing::debug!("docker-label services: request failed"))
        .ok()?;
    if !resp.status().is_success() {
        tracing::debug!("docker-label services: status {}", resp.status());
        return None;
    }
    if resp.content_length().is_some_and(|n| n as usize > MAX_BODY) {
        tracing::debug!("docker-label services: body too large");
        return None;
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_BODY {
            tracing::debug!("docker-label services: body too large");
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    let parsed = parse(&body);
    if parsed.is_none() {
        tracing::debug!("docker-label services: unexpected response shape");
    }
    parsed
}

fn parse(body: &[u8]) -> Option<Vec<Discovered>> {
    let v: Json = serde_json::from_slice(body).ok()?;
    let mut out = Vec::new();
    for g in v.as_array()? {
        collect(g, 0, &mut out)?;
    }
    Some(out)
}

/// `None` when the shape is wrong, so the whole response is dropped.
fn collect(group: &Json, depth: usize, out: &mut Vec<Discovered>) -> Option<()> {
    if depth > MAX_DEPTH {
        return None;
    }
    let obj = group.as_object()?;
    let gname = obj.get("name")?.as_str()?;
    if let Some(services) = obj.get("services") {
        for s in services.as_array()? {
            let s = s.as_object()?;
            let name = s.get("name")?.as_str()?;
            let text = |k: &str| s.get(k).and_then(Json::as_str).unwrap_or("");
            if out.len() >= MAX_ENTRIES {
                return Some(());
            }
            out.push(Discovered {
                group: gname.to_string(),
                name: name.to_string(),
                href: text("href").to_string(),
                icon_url: super::icons::preview_url(text("icon")).unwrap_or_default(),
            });
        }
    }
    if let Some(groups) = obj.get("groups") {
        for g in groups.as_array()? {
            collect(g, depth + 1, out)?;
        }
    }
    Some(())
}

fn has_service(items: &[Item], group: &str, name: &str) -> bool {
    items.iter().any(|i| match i {
        Item::Group(g) => {
            (g.name == group
                && g.items
                    .iter()
                    .any(|c| matches!(c, Item::Service(s) if s.name == name)))
                || has_service(&g.items, group, name)
        }
        Item::Service(_) => false,
    })
}

fn in_file(doc: &ServicesDoc, group: &str, name: &str) -> bool {
    doc.groups.iter().any(|g| {
        (g.name == group
            && g.items
                .iter()
                .any(|c| matches!(c, Item::Service(s) if s.name == name)))
            || has_service(&g.items, group, name)
    })
}

fn not_in_file(all: Vec<Discovered>, doc: &ServicesDoc) -> Vec<Discovered> {
    all.into_iter()
        .filter(|d| !in_file(doc, &d.group, &d.name))
        .collect()
}
