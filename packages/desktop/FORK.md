# ishayu fork of OpenCode (Rune)

Branch `ishayu` of the user's fork of `anomalyco/opencode`. It adds Claude Code-style session
nesting and moving sessions between projects to the desktop app's **Customize** sidebar
(Settings › Experimental › Sidebar organize: Customize). The server half (what a nested session
*does*: updates to its parent) is the `session-nesting` server plugin in the user's agents repo
(`plugins/session-nesting`, documented in its `docs/session-nesting.md`).

Upstream `dev` is merged into `ishayu` regularly, so the fork keeps its code in new files and
touches upstream files only with small hook lines marked `// ishayu: nesting`
(`git grep -n "ishayu: "` lists them all; close-archives hooks say `// ishayu: close archives`).

## What it adds

- **Nesting.** Right-click a session row or an open tab (Customize; the rows show in every session menu
  that has a Delete row):
  - **Nest under ▸** the 15 most recently active sessions of the same project (not archived, not
    plain subagents, never itself or a session nested under it) **▸ Wake parent on each turn** or
    **Quiet (parent reads it next turn)**.
  - While nested: **Switch to quiet / Switch to wake**, **Detach to top level**.
  - A subagent: **Detach to top level**. A detached subagent: **Re-attach to parent**.
  - The sidebar shows a session under its effective parent, indented like a subagent, and keeps a
    user-nested session visible when View options › Show subagents is off (only real, non-detached
    subagents follow that setting). A user-chosen parent that is not listed, archived or now in
    another project shows the session at the top level instead.
  - **Folding.** A listed (not open-tab) row with sessions shown under it gets a chevron in its
    indent (over a project avatar, on hover). Parents start folded: their subagents hide and the
    row counts them. The chevron unfolds them. Open parents are kept in `customize.collapsed` as
    `nest:<row key>` → `false`, and folding removes the entry. The current session and the rows
    above it always show. Subagents of an open tab follow their tab and are not folded
    (`customized::{folded, hidden}`, `rows::session_row`'s `fold`).
- **Archive, cascading.** **Archive** in the right-click menu of a session row or an open tab (any
  non-archived session on the window's server, subagents included), and the Customize selection
  bar's Archive (which can now select subagents), archive the session and every session shown
  nested under it (`shell::nesting::archive`). Each goes through upstream's archive
  (`App::archive_any_session`, the body of `archive_session_as` without its root-only guard): it
  leaves the list and its tab at once, a refusal puts it back, and they all join one undo batch, so
  the "N sessions archived" toast's Undo or one ⌘Z restores the whole group (⇧⌘Z archives it again).
  Plain subagents under the group are not archived themselves: as upstream's, they hide with their
  archived parent (`customized::gather`) and come back with it. Upstream's own archive now also
  takes a detached or user-nested subagent, and those are filed in the Archived list (`inbox_file`)
  and can be unarchived from a selection. Limitation: the server's archived page is fetched with
  `parentID=null`, so an archived subagent drops out of the Archived list (Inbox layout, New
  navigation) after a reload; while its batch is kept, Undo or ⌘Z still bring it back.
- **Moving between projects.** Drag a session row onto another project's section (its header or
  its rows): the section lights up and the drop moves the session, and every session nested under
  it, to that project's folder (`POST /api/session/:id/move`). Same server only (the window's).
  **Move to project ▸** in the right-click menu does the same for rows *and* open tabs.
  Open tabs are not dragged across sections: their drag belongs to the tab strip, which keeps a tab
  between its section's header and footer (`view::tab_strip::grouped_strip`); changing that would
  mean editing the strip's drag machine upstream.

- **Restored tabs.** The session list holds only the newest top-level sessions, so a restored tab of a
  subagent or an older session was unknown: its menu had no Archive/nesting and Rename/Delete were off. When
  the list lands, the app now reads every open tab's missing session; until then the tab's menu still offers
  Archive, which archives on the server and closes the tab (no undo for that case).

- **Closing a tab archives the session** (Settings › General › *Closing a tab archives the session*, on by
  default; `rune.settings` `closeArchives`). Every close a person makes on a session tab (the tab's ×, middle
  click, ⌘W / ⌥⌘W, the tab menu's Close / Close Others / Close to the Right, the narrow drawer's ×, closing a
  section, tab group or selection of tabs) stops the session if it is running (`Write::Interrupt`, the Stop
  button's request) and archives it with the sessions nested under it, through the same path as Archive
  (`nesting::archive::tree`): it leaves the sidebar, its tab closes, and the "N sessions archived" toast or ⌘Z
  restores it (undo doesn't restart the run). **⇧⌘T** / Recently closed on such a tab undoes the archive batch
  that holds it (as ⌘Z would, its tab back in place and shown); after a relaunch, when ⌘Z no longer has the
  batch, it unarchives that session alone and reopens its tab. Not archived, closed as upstream: drafts, tabs
  whose session the window doesn't know or that is already archived, plain subagents (never their parent), the
  Inbox layout (it archives already), a pinned session's middle click (it unpins), and every close made as a
  side effect (quit, closing a window or project, switching navigation or servers, plugins): those call
  `App::close_tab` directly, which is not hooked. If the archive can't be sent (no writer, read-only server)
  the tab just closes.

## Metadata contract (shared with the server plugin)

```
metadata.nest = { "parent": "<sessionID>", "mode": "wake" | "quiet" }   nested by the user
metadata.nest = { "detached": true }                                   subagent shown at the top level
```

Effective display parent = `nest.parent` if set; else none if `nest.detached`; else the server's
`parentID`. A missing or unknown `mode` is `wake` (as the plugin reads it). A metadata update
replaces the whole object, so the app reads the session's current metadata, changes only `nest`
and writes it back (`Server::set_nest`). Detach writes `{"detached": true}` for a session with a
server parent and removes `nest` otherwise; Re-attach removes `nest`.

Design note: `SessionInfo::parent` stays the server's `parentID`. The rest of the app reads it as
"is a subagent" (archive and its cascades, delete, notifications, sounds, inbox, cost roll-ups, the
composer's agent picker, title generation, recent-list pruning), so only the Customize sidebar (and
the fork's archive, which archives what it shows nested) uses the effective parent (`SessionInfo::display_parent`, `shell::nesting::shown_parent`). `nest` lives
in the boxed `SessionRare` (no cost for sessions without one) and is parsed by both session
decoders; `session.metadata.updated` events and session re-reads keep it current, and the sidebar
stamp hashes it so a change redraws the sidebar.

## Files

New (all the logic):

| File | What |
| --- | --- |
| `crates/opencode-kit/src/model/nest.rs` | `Nest`/`NestMode`, parsing (`Value` and streaming), `SessionInfo::{nest, set_nest, display_parent, plain_subagent, detached_nest}`, `descendants`, `would_cycle`, `candidates`, read-modify-write `Server::set_nest` |
| `apps/desktop/src/shell/nesting/mod.rs` | effective parent for the sidebar, stamp hashing, `session.metadata.updated` |
| `apps/desktop/src/shell/nesting/menu.rs` | the right-click rows and what they run |
| `apps/desktop/src/shell/nesting/drag.rs` | row drag source, project-section drop targets and their highlight state machine |
| `apps/desktop/src/shell/nesting/ops.rs` | the server writes (nest, move with descendants) |
| `apps/desktop/src/shell/nesting/archive.rs` | Archive with the sessions nested under it (menu row and Customize selection bar) |
| `apps/desktop/src/shell/nesting/close.rs` | closing a session tab archives it (single and bulk closes), ⇧⌘T undoing that archive |
| `scripts/ishayu-mac.sh` | macOS build + install of the fork |
| `FORK.md` | this file |

Upstream files touched (hook lines only):

| File | Why |
| --- | --- |
| `crates/opencode-kit/src/model/mod.rs` | declares `pub mod nest` |
| `crates/opencode-kit/src/model/session.rs` | `SessionRare.nest` field, `is_empty`/`pack` include it, size lock 32 → 40 B |
| `crates/opencode-kit/src/model/parse/mod.rs` | `parse_session` reads `metadata.nest` |
| `crates/opencode-kit/src/model/parse/session_wire.rs` | streaming decoder reads `metadata.nest` instead of skipping `metadata` |
| `features/session-menu/src/host.rs` | `fork_menu_extra` / `run_fork_menu_extra` host extension points (default: none) |
| `features/session-menu/src/lib.rs` | inserts the extra rows before Delete for rows and tabs, and runs them |
| `apps/desktop/src/session/menu.rs` | the App host implements the two extension points |
| `apps/desktop/src/shell/mod.rs` | declares `mod nesting` |
| `apps/desktop/src/shell/view/sidebar/customized.rs` | `gather` hides only plain subagents and uses the effective parent; `build_view` stops re-hiding nested rows; project headers and footers become drop targets |
| `apps/desktop/src/shell/view/sidebar/rows.rs` | Customize session rows become drag sources |
| `apps/desktop/src/shell/view/sidebar/list_stamp.rs` | the sidebar stamp hashes `nest` |
| `apps/desktop/src/session/inbox/archive.rs` | `archive_session_as`'s guard moves in front of `archive_any_session` (its old body) and lets detached/user-nested subagents and ⇧⌘Z through; `inbox_file` files all but plain subagents |
| `apps/desktop/src/shell/view/sidebar/selection/actions.rs` | the selection bar's Archive goes through `nesting::archive::selected`; Unarchive takes all but plain subagents |
| `apps/desktop/src/shell/view/sidebar/customized.rs` | (also) every Customize row is archivable in multi-select |
| `apps/desktop/src/session/events/mod.rs` | applies `session.metadata.updated` |
| `apps/desktop/src/shell/tabs/strip_motion.rs` | `close_tab_animated` (×, middle click, ⌘W, tab menu Close/Others/Right) goes through `nesting::close::tab` (`// ishayu: close archives`) |
| `apps/desktop/src/shell/tabs/actions.rs` | `close_tabs_bulk` goes through `nesting::close::tabs`; `reopen_closed` (⇧⌘T, Recently closed) through `nesting::close::reopened` |
| `apps/desktop/src/shell/narrow.rs` | the narrow drawer's tab × goes through `nesting::close::tab` |
| `apps/desktop/src/session/composer/undo.rs` | `undo_archive_of`: undo the archive batch holding a session, as its toast's Undo |
| `apps/desktop/src/session/inbox/trail.rs` | `Trail::holding`: the batch holding a session |
| `features/settings/src/lib.rs` | `Settings::close_archives` (`closeArchives`, default on) |
| `features/settings/src/pages/general.rs` | the General switch row |
| `crates/opencode-i18n/locales/rune/en.json` | its title and description (`rune.settings.general.row.closeArchives.*`, English only) |
| `apps/desktop/src/session/events/incoming.rs` | a re-read session whose `nest` changed counts as changed; when the session list lands, open tabs whose session it lacks are read (`nesting::load_open_tabs`) |

Like upstream, the fork has no automated tests (`AGENTS.md` › No tests); `scripts/arch-check.sh` passes.
Strings in the new menu rows and toasts are plain English, not `opencode_i18n` keys; the settings row needs
keys (`PreferenceRow` takes `opencode_i18n::Key`), so it has two English-only keys in `rune/en.json`.

## Build channel (why the fork must set one)

`OPENCODE_RUNE_BUILD_CHANNEL` is compiled in (`option_env!`). Unset, the app reports channel
`local` (`surfaces/updater.rs` `build_channel`), which unlocks the dev-only experiments: Sidebar
organize Recent and Consolidated (`features/settings/src/prefs.rs` `Organize::options`) and New
navigation (`features/settings/src/new_navigation.rs` `available`) appear for `local`, `dev` and
`pr-*`. A build with `OPENCODE_RUNE_BUILD_CHANNEL=stable` (or `beta`) offers only List and
Customize, as the user's installed release does. The channel also picks:

- the data folder: `stable` → `~/Library/Application Support/rune-opencode.stable` (the official
  stable app's, so the fork opens with your settings, servers and tabs), `beta` →
  `rune-opencode.beta`, anything else → `rune-opencode` (dev's); a debug build always uses
  `rune-opencode.debug`;
- the updater's bundle id (`features/updater/src/config.rs` `TEAM_BUNDLE_ID`): stable →
  `ai.opencode.desktop`. The macOS updater only runs in an app whose bundle id matches it
  (`rune-update` `MacPlatform::from_bundle`), so a fork with its own bundle id never updates itself.

## Building for macOS (Apple Silicon)

Install once:

1. Xcode Command Line Tools: `xcode-select --install` (clang, git, python3).
2. Rust via rustup: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`, then open a
   new shell. `rust-toolchain.toml` makes rustup fetch the pinned toolchain (1.99.1) on first build.
3. Network access on the first build: Cargo fetches Rune from GitHub and the terminal crate
   downloads its own Zig to build Ghostty's VT library.

Build and install:

```sh
git clone <your fork> opencode && cd opencode && git checkout ishayu   # or: git pull
packages/desktop/scripts/ishayu-mac.sh                    # release-quick profile
PROFILE=release packages/desktop/scripts/ishayu-mac.sh    # fully optimised, much slower
```

The script builds with `OPENCODE_RUNE_BUILD_CHANNEL=stable`,
`OPENCODE_RUNE_BUNDLE_ID=ai.opencode.desktop.ishayu` and `OPENCODE_RUNE_APP_NAME="OpenCode Fork"`
(override any of them in the environment), then installs `~/Applications/OpenCode Fork.app`
(ad-hoc signed, dev icon) through `apps/desktop/scripts/bundle.sh` and opens it.

Coexisting with the official app:

- The official `OpenCode.app` stays installed and keeps auto-updating itself; its updater never
  touches `OpenCode Fork.app`, and the fork has no updater (rebuild to update it).
- Both use the same data folder (`rune-opencode.stable`), and the app runs one process per data
  folder, so run one at a time: quit OpenCode before opening OpenCode Fork, and the other way
  round. To run both at once, build with `OPENCODE_RUNE_BUILD_CHANNEL=beta` (its own folder,
  settings start fresh; pick Sidebar organize › Customize again). If your installed app is the beta
  channel (`ls ~/Library/Application\ Support | grep rune-opencode`), use `beta` to share its folder.
- Both talk to the same OpenCode server. The fork doesn't bundle `opencode-cli`; it uses the
  configured or remote server, or the `opencode` on your PATH, like a local dev build.
- To go back, quit the fork and drag `~/Applications/OpenCode Fork.app` to the Trash.

## Checks

```sh
cd packages/desktop
cargo check -p opencode-desktop
cargo clippy -p opencode-desktop -p opencode-kit -p opencode-feature-session-menu
bash scripts/arch-check.sh
```
