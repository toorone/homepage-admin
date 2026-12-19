# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.0.3] - 2026-12-19

### Added
- Links to Homepage's documentation next to each place where you set options: services, widgets, bookmarks, groups, settings, Docker and the environment-variable hints.
- Add widget is now a picker of cards, one per widget, each with a short description. Clicking a card adds that widget and opens its form. "Other type…" is still there for anything the cards don't cover.
- The 14 info widgets (clock, search, weather and so on) have their own forms with proper controls: switches, choices and number boxes, instead of a plain list of fields. Options the form doesn't know are kept as they are.
- The widget type in a service's editor is a searchable picker. Type to narrow the list, or type a type that isn't listed.

### Changed
- New services, groups and bookmarks are named in a dialog inside the admin, not the browser's own pop-up. A name that is taken or not allowed shows its message in the dialog, and nothing is created.
- Short choices in Settings and in the editors are segmented buttons, and the remaining drop-downs are styled to match the admin.
- The key/value field list has a type toggle (text, number, on/off), switches for on/off values and sub-rows for nested values. Saving without editing still leaves the file unchanged.

## [1.0.2] - 2026-12-19

### Fixed
- A bookmark group taken off its tab (in its editor, or by deleting the tab) now goes back to the bookmarks. Before, it kept an empty entry in `settings.yaml` → `layout`, so Homepage still showed it apart, among the service groups. The entry is kept when it holds other settings, or when a service group of the same name uses it.

## [1.0.1] - 2026-12-18

### Changed
- The Tab field in the service group and bookmark group editors is now a list to pick from: "Every tab", each existing tab, or "New tab" with a box for its name. It used to be a text box with suggestions. A group is on one tab at a time, as in Homepage.

## [1.0.0] - 2026-12-18

First public release, built for Homepage v2.10.0.

### Added

#### Services board
- Groups and services on a drag-and-drop board: reorder services, move them between groups, reorder groups (written to both `services.yaml` and `settings.yaml` → `layout`, as Homepage orders them), nested subgroups.
- Side panel per service: name, URL, icon with live preview, description, site monitor, ping, Docker server/container, link target, show stats.
- Service widget section: type picker for every Homepage v2.10.0 widget type, URL, masked credentials, and a key/value editor for all other widget fields; an "Other fields" editor for unknown service keys.
- Add, duplicate, rename and delete services and groups; group settings (tab, style, columns, header, icon, initially collapsed).
- Services Homepage discovers from container labels or Kubernetes, shown read-only below the board (fetched from Homepage's `/api/services`).

#### Bookmarks
- Bookmark groups and bookmarks on the same board: add, edit (abbreviation, URL, icon, description), duplicate, delete, drag to reorder and move.

#### Widgets
- The dashboard's header info widgets as a sortable list, with each widget's common options and a key/value editor for the rest.

#### Settings
- Title, description, favicon, theme, colour, header style, background, layout, behaviour, quick launch and providers as a form with a section index, plus an "Other settings" editor.
- The Save bar appears only while there are unsaved edits, and leaving the page with unsaved edits asks first.

#### Docker
- The connections in `docker.yaml`: socket or host/port, protocol, TLS files, swarm; add, edit and delete.

#### Files
- Editors for `custom.css` and `custom.js`, `kubernetes.yaml` and `proxmox.yaml`, and a raw editor for every YAML file; YAML must parse before it is saved.

#### History & undo
- A change journal: every save is recorded with a plain summary (for example `Deleted service “Plex” from “Media”`) and a local date and time.
- Per-file history with a diff against the current file and one-click "Restore to before this change".
- Undo button on the toast after every delete (service, bookmark, group, widget, Docker connection, tab), refused safely if the files changed since.
- A permanent copy of each original hand-written file, kept before the first save.

#### Tabs
- Tab bars on Services and Bookmarks that match Homepage's rules: create, rename (or merge), reorder by dragging, and delete tabs (deleting a tab keeps its groups); drag a group onto a tab to move it.

#### Safety
- Hash checks: a save based on a stale page is refused (409) and the file is left untouched.
- Backups of the previous file before every write, `BACKUP_KEEP` per file, written `0600` in `0700` folders.
- Atomic writes: temp file in the same folder, `fsync`, owner and mode set, then rename; a two-file save rolls back the first file if the second fails.
- Type-safe YAML: output is parsed back and compared before it is written; strings that would change type are quoted; `{{HOMEPAGE_VAR_*}}` / `{{HOMEPAGE_FILE_*}}` placeholders are never expanded; unknown keys and key order are kept.
- Host allowlist (`ALLOWED_HOSTS`, required) against DNS rebinding.
- CSRF guards: writes need a matching `Origin`/`Referer` and the htmx request header.
- Secrets hidden: credential fields are masked, raw files and backup diffs stay hidden until asked for, and values are never logged.

#### Design
- A consistent, accessible interface in light and dark with drop shadows, styled confirm dialogs and toasts, keyboard focus rings and a mobile layout.
- The admin follows Homepage's own `theme` and `color` palette from `settings.yaml`, with a light/dark toggle when no theme is set.
- A quiet notice when a Homepage newer than v2.10.0 is released (`UPDATE_CHECK`).

#### Setup
- The Homepage config folder is set in one place in `docker-compose.yml` (`HOMEPAGE_CONFIG`), shared by Homepage and the admin.
- The app's version is shown in the top bar, logged at startup and printed by `homepage-admin --version`.

#### Docker image
- Multi-stage image on distroless, built for `linux/amd64` and `linux/arm64`, with a built-in `HEALTHCHECK`, `PUID`/`PGID` privilege drop.

[Unreleased]: https://github.com/toorone/homepage-admin/compare/v1.0.3...HEAD
[1.0.3]: https://github.com/toorone/homepage-admin/compare/v1.0.2...v1.0.3
[1.0.2]: https://github.com/toorone/homepage-admin/compare/v1.0.1...v1.0.2
[1.0.1]: https://github.com/toorone/homepage-admin/compare/v1.0.0...v1.0.1
[1.0.0]: https://github.com/toorone/homepage-admin/releases/tag/v1.0.0
