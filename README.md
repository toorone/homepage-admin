# homepage-admin

A web admin for the [Homepage](https://github.com/gethomepage/homepage) dashboard: edit your services, bookmarks, widgets and settings in the browser, with drag and drop, instead of editing YAML over SSH.

[![CI](https://github.com/toorone/homepage-admin/actions/workflows/ci.yml/badge.svg)](https://github.com/toorone/homepage-admin/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/toorone/homepage-admin)](https://github.com/toorone/homepage-admin/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

![The Services board in the dark theme](docs/screenshots/services-dark.png)

It runs as a second container next to Homepage and edits the same `config` folder. Homepage watches its files, so a save shows up on the dashboard on the next refresh. It is one small Rust binary (axum, askama, htmx, SortableJS) with no build step for the front end: its scripts, styles and font are embedded in the binary. Service icons load from jsDelivr, as Homepage's do.

## What it does

- **Services**: groups and services on a drag-and-drop board. Reorder services, move them between groups, reorder groups, nest subgroups, and set each group's layout (tab, style, columns, header, icon). Each service opens a side panel with its fields, its widget (searchable type picker, URL, credentials masked) and a key/value editor for everything else. Services Homepage discovers from container labels or Kubernetes are shown read-only below the board.
- **Bookmarks**: the same board for bookmark groups and bookmarks.
- **Widgets**: the info widgets in your dashboard header (clock, search, weather, resources, ...) as a sortable list, added from a card picker, each with its own form of switches, choices and fields.
- **Settings**: title, theme, colour, background, layout and behaviour as a form, plus an "Other settings" editor for any key the form doesn't know. Provider API keys are always hidden.
- **Docker**: the connections in `docker.yaml` (host and port, or a socket).
- **Files**: `custom.css`, `custom.js`, `kubernetes.yaml`, `proxmox.yaml`, and a raw editor for every YAML file.
- **History**: every change in plain words ("Deleted service “Plex” from “Media”"), a diff against the current file, and one-click restore.
- **Tabs** on Services and Bookmarks: create, rename, reorder and delete tabs, and drag a group onto a tab to move it there, exactly as Homepage shows them.
- **Undo**: every delete shows a toast with an **Undo** button.
- **Follows your Homepage theme**: the admin uses the `theme` (dark/light) and `color` palette from your `settings.yaml`, so it looks like your dashboard. With no `theme` set it starts dark and shows a light/dark toggle, as Homepage does.

## Screenshots

| | |
|---|---|
| ![Services, light theme](docs/screenshots/services-light.png) | ![Bookmarks](docs/screenshots/bookmarks.png) |
| Services (light) | Bookmarks |
| ![Editing a service](docs/screenshots/edit-panel.png) | ![Delete confirmation](docs/screenshots/confirm-dialog.png) |
| Editing a service | Every delete asks first, and can be undone |
| ![Settings](docs/screenshots/settings.png) | ![History](docs/screenshots/history.png) |
| Settings | History with one-click restore |
| ![The widget picker, a grid of cards](docs/screenshots/widget-picker.png) | ![The Date and time widget form](docs/screenshots/widget-form.png) |
| Add a widget by picking its card | Each info widget has its own form |

<p align="center"><img src="docs/screenshots/mobile.png" alt="The Services board on a phone" width="300"></p>

## Quick start

Add the `homepage-admin` service to the compose file that runs Homepage. Both containers must mount the **same** config folder at `/app/config`:

```yaml
services:
  homepage:
    image: ghcr.io/gethomepage/homepage:latest
    ports:
      - 3000:3000
    volumes:
      - /opt/homepage/config:/app/config
    environment:
      PUID: 1000
      PGID: 1000
      HOMEPAGE_ALLOWED_HOSTS: localhost:3000,homepage:3000,homepage.example.lan

  homepage-admin:
    image: ghcr.io/toorone/homepage-admin:latest
    ports:
      - 3001:3001   # firewall this; see Security model
    volumes:
      - /opt/homepage/config:/app/config   # the same folder as Homepage
    environment:
      PUID: 1000
      PGID: 1000
      ALLOWED_HOSTS: admin.example.lan,localhost:3001   # required
      HOMEPAGE_URL: http://homepage.example.lan          # optional: "Open dashboard" link
      HOMEPAGE_API_URL: http://homepage:3000             # optional: discovered services
    restart: unless-stopped
```

```sh
docker compose up -d
```

Open `http://localhost:3001` (or the name you listed in `ALLOWED_HOSTS`). A complete, commented example is in [`compose.example.yaml`](compose.example.yaml).

The image is published for `linux/amd64` and `linux/arm64`. `latest` always follows the newest release; each release also gets version tags (`X.Y.Z`, `X.Y`, `X`) if you'd rather pin one.

> **GHCR visibility:** new GHCR packages start private. After the first release, the owner makes the package public once: repository → **Packages** → **homepage-admin** → **Package settings** → **Change visibility** → **Public**. Until then, `docker pull` without logging in fails.

### Build from source

```sh
git clone https://github.com/toorone/homepage-admin
cd homepage-admin
docker build -t homepage-admin .
```

and use `image: homepage-admin` (or `build: .` in a compose file inside the clone). Without Docker: `cargo build --release` gives `target/release/homepage-admin`; run it with `CONFIG_DIR` and `ALLOWED_HOSTS` set.

## Point it at your Homepage

The admin edits whatever folder is mounted at `/app/config` in its container. That must be the folder Homepage mounts as its own `/app/config`. In [`compose.example.yaml`](compose.example.yaml) the line is:

```yaml
    volumes:
      - ${HOMEPAGE_CONFIG:-../homepage/config}:/app/config
```

Either set `HOMEPAGE_CONFIG` in a `.env` file next to the compose file:

```sh
HOMEPAGE_CONFIG=/opt/homepage/config
```

or write your folder into the volume line directly. Without either it uses `../homepage/config`. (Outside Docker, set `CONFIG_DIR` instead.)

## Configuration

All settings are environment variables.

| Variable | Purpose | Default |
|---|---|---|
| `ALLOWED_HOSTS` | **Required.** The `host[:port]` names you open the admin under, comma-separated, e.g. `admin.example.lan,192.168.1.20:3001`. Requests with any other `Host` header get 403, which blocks DNS-rebinding attacks. Startup fails without it. | none |
| `ALLOWED_ORIGINS` | Origins accepted on write requests, comma-separated, e.g. `https://admin.example.lan` | any origin whose `host[:port]` is in `ALLOWED_HOSTS` |
| `CONFIG_DIR` | Homepage config folder | `/app/config` |
| `BACKUP_DIR` | Where backups and the change journal go. Must not be `CONFIG_DIR` or a folder that contains it (startup fails; paths are compared as written, so a symlink or `..` to the same folder is not caught). The app makes it private (`0700`). | `$CONFIG_DIR/.admin-backups` |
| `BACKUP_KEEP` | Backups kept per file; at least `1` | `50` |
| `BIND` | Listen address | `0.0.0.0:3001` |
| `HOMEPAGE_URL` | Homepage's address **as your browser reaches it**, for the "Open dashboard" link. Also used for the discovered-services fetch unless `HOMEPAGE_API_URL` is set. | unset |
| `HOMEPAGE_API_URL` | Address the **admin container** uses to fetch Homepage's `/api/services` (e.g. `http://homepage:3000` on a shared Docker network). Its `host:port` must be in Homepage's `HOMEPAGE_ALLOWED_HOSTS`. | `HOMEPAGE_URL` |
| `UPDATE_CHECK` | `false`, `0` or `no` turns off the update notice. When on, the admin asks `api.github.com` for Homepage's latest release (at start, then every 12 hours, in the background) and shows a quiet notice when a Homepage newer than the one it was built for is out. Nothing about your setup is sent. | on |
| `PUID` / `PGID` | User and group to run as and to own written files; set both or neither. When started as root the app drops to them before it listens. | unset: the current user |

### Version

The running version is shown quietly next to the name in the top bar (`v1.0.0`, hidden on narrow screens), logged at startup (`homepage-admin 1.0.0 listening on ...`), and printed by `homepage-admin --version` (which needs no configuration).

### Health check

The image has a `HEALTHCHECK` (every 30 s): the binary runs `homepage-admin --healthcheck`, which asks `GET /healthz` on `BIND` (on `127.0.0.1` when `BIND` is `0.0.0.0`) and exits 0 on `200`. `/healthz` answers for any `Host` header; every other route requires one listed in `ALLOWED_HOSTS`.

### Users and permissions

Set `PUID` and `PGID` together, normally to the values Homepage uses. The container starts as root only long enough to create the backup folder (`0700`) and give it to `PUID:PGID`, then drops root for good (`setgroups`/`setgid`/`setuid`) and logs `dropped privileges to UID:GID`. The config folder must be writable by `PUID:PGID`, as it already is for Homepage. Alternatively set `user: "1000:1000"` in compose.

Saved files keep their permission bits (a new file gets `0644`). Backups can contain secrets, so they are written `0600` in `0700` folders.

## Security model

**There is no built-in login.** homepage-admin is meant for a trusted LAN, behind a reverse proxy with forward-auth (Authelia, Authentik, ...). Never expose it to the internet directly: anyone who can reach it can edit your dashboard config.

The example publishes port 3001 so a proxy on another machine can reach it. Firewall that port so only the proxy can connect, for example:

```sh
# allow only the proxy (here 192.168.1.10) to reach the admin port
sudo ufw allow from 192.168.1.10 to any port 3001 proto tcp
sudo ufw deny 3001/tcp
```

Docker's published ports bypass some host firewalls (plain ufw rules among them); if so, filter in the `DOCKER-USER` iptables chain, or publish on one interface only, e.g. `192.168.1.20:3001:3001`. If the proxy runs on the same host, publish nothing and put both containers on one Docker network.

What the app guards on its own:

- **Host allowlist**: every request's `Host` must be in `ALLOWED_HOSTS` (blocks DNS rebinding).
- **Cross-site writes**: every write must carry a matching `Origin` (or `Referer`) and the htmx request header, so another site can't post forms to it, even through your forward-auth session.
- **Secrets stay hidden**: API keys, passwords and tokens are masked in forms (leave a field blank to keep its value), raw YAML and backup diffs stay hidden until you click **Show contents** / **Show secrets**, and values are never written to logs.
- **No Docker socket**: discovered services come from Homepage's own API; the admin never touches Docker.
- **What it loads from outside**: the page's scripts, styles and font are served by the admin itself. Service and bookmark icons load from jsDelivr (`cdn.jsdelivr.net`), as Homepage's do, so your browser asks that CDN for icon names you use; a full URL icon loads from wherever it points. The admin server itself only contacts `api.github.com` for the update notice (turn off with `UPDATE_CHECK=false`) and your Homepage for discovered services.

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## How saving works

Every change, whether a form, a drag or a raw edit, goes through one write path:

1. **Hash check.** The page remembers the hash of the file it was drawn from. If the file changed since (another tab, a hand edit), the save is refused with a message and nothing is written; reload and retry.
2. **Validate.** The new YAML is written to memory, parsed back and compared, so a value can't silently change type (`"08"` stays a string, `yes` doesn't become `true`).
3. **Backup.** The current file is copied to `BACKUP_DIR` first, keeping the newest `BACKUP_KEEP` per file. Before its very first save the app also keeps your untouched original, which is never pruned.
4. **Atomic write.** The file is written to a temp file in the same folder, `fsync`ed, given the right owner and mode, and renamed over the original, so Homepage never reads a half-written file.

Each save is recorded in a change journal with a plain summary. **History** lists those changes per file; open one to see the diff against the current file, or click **Restore to before this change** (restoring is itself a save, with its own backup). After a delete, the toast's **Undo** puts back everything that change touched, as long as the files haven't changed since.

Saving rewrites the whole file: comments in hand-written files are dropped on the first save (the original copy keeps them). Key order and unknown keys are kept, and `{{HOMEPAGE_VAR_*}}` / `{{HOMEPAGE_FILE_*}}` placeholders are never expanded.

## Discovered services

The Services board lists services Homepage discovers from container labels or Kubernetes, read-only, under "Discovered by Homepage". For it to show up:

- The admin container must reach Homepage: set `HOMEPAGE_API_URL` (e.g. `http://homepage:3000`; inside the admin container `localhost` is the admin itself).
- That `host:port` must be in Homepage's `HOMEPAGE_ALLOWED_HOSTS`, or Homepage rejects the request.
- Homepage's own Docker or Kubernetes integration must be working.

The admin asks `/api/services` in the background at most once a minute with a 2-second limit, ignores redirects and never uses `HTTP_PROXY`. If Homepage can't be reached the section is simply not shown.

## Compatibility

Built and tested against **Homepage v2.10.0** (the round-trip tests use its skeleton configs). Unknown keys are kept exactly as they are on every save, so newer Homepage releases keep working: new options show up in the generic key/value editors until the forms learn them. With `UPDATE_CHECK` on, the admin tells you when a newer Homepage is out.

## Development

You need stable Rust and Node.js (the JavaScript tests use only Node's built-ins).

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
for f in tests/js/*.js; do node "$f" || exit 1; done
```

Run it locally against a scratch copy of the test fixtures:

```sh
cp -r tests/fixtures/user /tmp/hp-config
CONFIG_DIR=/tmp/hp-config ALLOWED_HOSTS=localhost:3001 BIND=127.0.0.1:3001 cargo run
```

The README screenshots are made by [`scripts/screenshots.py`](scripts/screenshots.py) (Python Playwright) from `tests/fixtures/user`. See [CONTRIBUTING.md](CONTRIBUTING.md) and the [CHANGELOG](CHANGELOG.md).

## License

[MIT](LICENSE) © 2026 toorone. Vendored front-end files keep their own licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

homepage-admin is an independent project and is not affiliated with the Homepage project.
