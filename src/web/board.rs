//! Loading both files and rendering the `#board` fragment.

use super::tabs::{tab_bar, TabView};
use super::AppError;
use crate::model::layout::Layout;
use crate::model::ops::effective_group_order;
use crate::model::services::{Item, ServicesDoc};
use crate::store::{ConfigFile, Hash, Store};
use crate::yaml::Value;
use askama::Template;

pub struct Loaded {
    pub doc: ServicesDoc,
    pub settings: Value,
    pub layout: Layout,
    pub hash_services: Hash,
    pub hash_settings: Hash,
    /// Docker-label services shown read-only; filled by the caller.
    pub discovered: Vec<super::discovered::Discovered>,
}

fn load_one(store: &Store, f: ConfigFile) -> Result<(Value, Hash), AppError> {
    store.load_yaml(f).map_err(|e| AppError::from_load(f, e))
}

pub fn load(store: &Store) -> Result<Loaded, AppError> {
    let (sv, hash_services) = load_one(store, ConfigFile::Services)?;
    let (settings, hash_settings) = load_one(store, ConfigFile::Settings)?;
    let doc = ServicesDoc::from_value(&sv)
        .map_err(|e| AppError::Shape(ConfigFile::Services, e.to_string()))?;
    let layout = Layout::from_settings(&settings)
        .map_err(|e| AppError::Shape(ConfigFile::Settings, e.to_string()))?;
    Ok(Loaded {
        doc,
        settings,
        layout,
        hash_services,
        hash_settings,
        discovered: Vec::new(),
    })
}

enum Row {
    Service {
        path: String,
        name: String,
        /// Resolved icon URL (Homepage's rules), or "" when there is none.
        icon_url: String,
        /// First letter of the name, shown when there is no icon or it fails to load.
        initial: String,
        /// Where the service points, without scheme or path, or "".
        host: String,
        /// The (sub)group it sits in, for the delete dialog.
        parent: String,
    },
    GroupOpen {
        path: String,
        name: String,
        /// Services inside, nested ones included.
        count: usize,
    },
    GroupClose,
}

struct GroupView {
    path: String,
    name: String,
    tab: String,
    /// Index into the cable palette, stable per position on the board.
    hue: usize,
    /// Number of services in the group, subgroups included.
    count: usize,
    rows: Vec<Row>,
}

#[derive(Template)]
#[template(path = "_board.html")]
struct BoardView {
    hash_services: String,
    hash_settings: String,
    board: &'static str,
    tabs: Vec<TabView>,
    total: usize,
    groups: Vec<GroupView>,
    found: Vec<FoundGroup>,
}

struct FoundRow {
    name: String,
    icon_url: String,
    initial: String,
    host: String,
}

struct FoundGroup {
    name: String,
    /// The group's tab (by its layout entry), or "".
    tab: String,
    hue: usize,
    rows: Vec<FoundRow>,
}

/// `https://192.168.1.10:8989/web` → `192.168.1.10:8989`. Takes the
/// authority first, then drops any userinfo.
pub fn host_of(href: &str) -> String {
    let rest = href.split_once("://").map(|(_, r)| r).unwrap_or(href);
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    auth.rsplit_once('@')
        .map(|(_, r)| r)
        .unwrap_or(auth)
        .to_string()
}

pub(crate) fn initial_of(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_string())
}

fn count_services(items: &[Item]) -> usize {
    items
        .iter()
        .map(|i| match i {
            Item::Service(_) => 1,
            Item::Group(g) => count_services(&g.items),
        })
        .sum()
}

fn flatten(items: &[Item], prefix: &str, parent: &str, rows: &mut Vec<Row>) {
    for (i, item) in items.iter().enumerate() {
        let path = format!("{prefix}.{i}");
        match item {
            Item::Service(s) => {
                let text = |k: &str| s.fields.get(k).and_then(|v| v.as_str()).unwrap_or("");
                rows.push(Row::Service {
                    path,
                    name: s.name.clone(),
                    icon_url: super::icons::preview_url(text("icon")).unwrap_or_default(),
                    initial: initial_of(&s.name),
                    host: host_of(text("href")),
                    parent: parent.to_string(),
                });
            }
            Item::Group(g) => {
                rows.push(Row::GroupOpen {
                    path: path.clone(),
                    name: g.name.clone(),
                    count: count_services(&g.items),
                });
                flatten(&g.items, &path, &g.name, rows);
                rows.push(Row::GroupClose);
            }
        }
    }
}

pub fn render_board(l: &Loaded, store: &Store) -> Result<String, AppError> {
    let mut groups = Vec::new();
    for (pos, i) in effective_group_order(&l.doc, &l.layout)
        .into_iter()
        .enumerate()
    {
        let g = &l.doc.groups[i];
        let tab = l.layout.tab(&g.name).unwrap_or_default();
        let mut rows = Vec::new();
        flatten(&g.items, &i.to_string(), &g.name, &mut rows);
        groups.push(GroupView {
            path: i.to_string(),
            name: g.name.clone(),
            tab,
            hue: pos % 6,
            count: count_services(&g.items),
            rows,
        });
    }
    let names: Vec<String> = l.doc.groups.iter().map(|g| g.name.clone()).collect();
    let tabs = tab_bar(&l.layout, "services", &names, store);
    let mut found: Vec<FoundGroup> = Vec::new();
    for d in &l.discovered {
        let row = FoundRow {
            name: d.name.clone(),
            icon_url: d.icon_url.clone(),
            initial: initial_of(&d.name),
            host: host_of(&d.href),
        };
        match found.iter_mut().find(|g| g.name == d.group) {
            Some(g) => g.rows.push(row),
            None => found.push(FoundGroup {
                tab: l.layout.tab(&d.group).unwrap_or_default(),
                name: d.group.clone(),
                hue: found.len() % 6,
                rows: vec![row],
            }),
        }
    }
    BoardView {
        found,
        hash_services: l.hash_services.to_string(),
        hash_settings: l.hash_settings.to_string(),
        board: "services",
        tabs,
        total: groups.iter().map(|g| g.count).sum(),
        groups,
    }
    .render()
    .map_err(|e| AppError::Internal(e.to_string()))
}
