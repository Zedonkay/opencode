//! Closing a session tab archives its session (Settings › General › "Closing a tab archives the
//! session", on by default). A person's close of a tab (its ×, a middle click, ⌘W and ⌥⌘W, the
//! tab menu's Close, Close Others and Close to the Right, the narrow drawer's ×, closing a section,
//! group or selection of tabs) stops the session if it runs and archives it with the sessions
//! nested under it (`archive::tree`): it leaves the sidebar, its tab closes on the archive's
//! springs, and the "N sessions archived" toast, ⌘Z, ⇧⌘T or Recently closed bring it back.
//!
//! Only these closes archive. A draft tab, a session the window doesn't know, an archived one, a
//! plain subagent (it hides with its parent, which is never archived for it) and every close made
//! as a side effect (quitting, closing a window or project, switching navigation, a plugin) close
//! the tab as upstream does: those call `App::close_tab` itself, not the entry points hooked here.

use rune::Tx;

use crate::App;
use crate::tabs::{ClosedTab, Tab};

/// Whether closing `tab` archives its session.
fn archives(s: &mut App, tab: &Tab) -> bool {
    if !s.settings.close_archives || tab.is_draft() || s.tab_layout() == crate::layout_state::TabLayout::Inbox {
        return false;
    }
    crate::servers::runtime::with_server_no_snap(s, &tab.server, |s| {
        s.session(&tab.id).is_some_and(|i| !i.is_archived() && !i.plain_subagent())
    })
    .unwrap_or(false)
}

/// A person closes tab `key`: archives its session instead when closing archives it. Whether it
/// took the close.
pub(crate) fn tab(s: &mut App, key: &str, tx: &mut Tx) -> bool {
    let Some(tab) = s.tab(key).cloned() else { return false };
    if !archives(s, &tab) {
        return false;
    }
    archive(s, &tab, tx);
    true
}

/// A person closes tabs `keys` at once: the others close together first, then the sessions are
/// archived, the shown one last so the page moves once. Whether it took the close.
pub(crate) fn tabs(s: &mut App, keys: &[String], tx: &mut Tx) -> bool {
    let mut gone = Vec::new();
    let mut rest = Vec::new();
    for key in keys {
        match s.tab(key).cloned() {
            Some(tab) if archives(s, &tab) => gone.push(tab),
            _ => rest.push(key.clone()),
        }
    }
    if gone.is_empty() {
        return false;
    }
    if !rest.is_empty() {
        s.close_tabs_bulk(&rest, tx);
    }
    let shown = s.current_tab();
    gone.sort_by_key(|t| shown.as_deref() == Some(t.uid().as_str()));
    for tab in gone {
        archive(s, &tab, tx);
    }
    true
}

/// Stops the running sessions of the group, then archives it on the tab's server. An archive the
/// server can't be asked for (no writer, a read-only server) leaves the session listed: its tab
/// then closes as it would have.
fn archive(s: &mut App, tab: &Tab, tx: &mut Tx) {
    crate::servers::runtime::with_server(s, &tab.server, |s| {
        for id in super::archive::group(s, &tab.id) {
            if s.busy(&id) && !s.stops.pending(&id) {
                // As Stop asks it (`Server::stop`); undoing the archive doesn't start it again.
                let _ = s.write(opencode_kit::client::Write::Interrupt(id));
            }
        }
        super::archive::tree(s, &tab.id, tx);
    });
    let uid = tab.uid();
    if s.tab(&uid).is_some() && !crate::tabs::strip_motion::closing_uid(s, &uid) {
        s.close_tab(&uid, tx);
    }
}

/// ⇧⌘T or Recently closed reopens `entry`. When its session is archived, the batch its archive
/// joined comes back as ⌘Z brings it (the sessions nested under it too, the tab in its place) and
/// the tab shows; past ⌘Z's reach (after a relaunch) the session alone is unarchived. The entry
/// to reopen as usual, or none when the undo reopened it.
pub(crate) fn reopened(s: &mut App, entry: ClosedTab, tx: &mut Tx) -> Option<ClosedTab> {
    if entry.tab.is_draft() {
        return Some(entry);
    }
    let (server, id, uid) = (entry.tab.server.clone(), entry.tab.id.clone(), entry.tab.uid());
    let archived = crate::servers::runtime::with_server_no_snap(s, &server, |s| {
        s.session(&id).or_else(|| s.inbox_archived().iter().find(|a| a.id == id)).is_some_and(|i| i.is_archived())
    })
    .unwrap_or(false);
    if !archived {
        return Some(entry);
    }
    // Back in the closed list, where the undo puts its tab back from.
    s.gestures.closed.push(entry);
    if !crate::undo::undo_archive_of(s, &(server.clone(), id.clone()), tx) {
        crate::servers::runtime::with_server(s, &server, |s| s.unarchive_session(&id));
        return s.gestures.closed.take(&s.tabs, Some(&id));
    }
    if s.tab(&uid).is_none() {
        return s.gestures.closed.take(&s.tabs, Some(&id));
    }
    if s.current_tab().as_deref() != Some(uid.as_str()) {
        s.select_tab(&uid, tx);
    }
    None
}
