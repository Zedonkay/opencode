//! Archive from the Customize sidebar: any session, a subagent too, and with it every session
//! shown nested under it. Each goes through upstream's archive (`App::archive_any_session`): it
//! leaves the list and its tab at once, a refusal puts it back, and the toast it joins ("N
//! sessions archived") and ⌘Z bring the whole group back together (`archive_trail`).
//!
//! Plain subagents under the group aren't archived themselves: as upstream's, they leave the list
//! with their archived parent and come back with it (`customized::gather`).

use rune::Tx;
use rustc_hash::FxHashMap;

use crate::App;
use crate::undo::By;

/// What archiving `id` archives: `id`, then the sessions the sidebar shows nested under it that
/// aren't plain subagents, none already archived.
pub(super) fn group(s: &App, id: &str) -> Vec<String> {
    let sessions = rune::Tracked::untracked(&s.sessions);
    let mut children: FxHashMap<&str, Vec<&opencode_kit::model::SessionInfo>> = FxHashMap::default();
    for info in sessions.iter().filter(|i| !i.is_archived()) {
        if let Some(parent) = super::shown_parent(s, info) {
            children.entry(parent).or_default().push(info);
        }
    }
    let mut out = Vec::new();
    if s.session_untracked(id).is_some_and(|i| !i.is_archived()) {
        out.push(id.to_owned());
    }
    let mut seen = vec![id];
    let mut stack: Vec<&opencode_kit::model::SessionInfo> = children.get(id).cloned().unwrap_or_default();
    while let Some(info) = stack.pop() {
        if seen.contains(&info.id.as_str()) {
            continue;
        }
        seen.push(info.id.as_str());
        if !info.plain_subagent() {
            out.push(info.id.to_string());
        }
        stack.extend(children.get(info.id.as_str()).into_iter().flatten().copied());
    }
    out
}

/// Archives session `id` on the window's server and the sessions nested under it.
pub(crate) fn tree(s: &mut App, id: &str, tx: &mut Tx) {
    for sid in group(s, id) {
        s.archive_any_session(&sid, By::Person, tx);
    }
}

/// The selection bar's Archive for one session: in Customize, which can select subagents, it
/// takes the session's nested ones too; elsewhere it is upstream's.
pub(crate) fn selected(s: &mut App, id: &str, tx: &mut Tx) {
    if s.nav_surface() == crate::tabs::actions::NavSurface::Customize {
        tree(s, id, tx);
    } else {
        s.archive_session(id, tx);
    }
}

/// Archive for a session the window hasn't loaded: the server archives it, its tab closes, and
/// its info is read back so the lists catch up. No undo entry: there is no row to put back.
pub(crate) fn unloaded(s: &mut App, id: &str, tx: &mut Tx) {
    let here = crate::servers::runtime::active(s).clone();
    if !s.write(opencode_kit::client::Write::Archive(id.to_owned())) {
        crate::status_toast::fail(s, "Couldn't archive the session", "The server didn't take the request.");
        return;
    }
    let tabs: Vec<String> = s.tabs.iter().filter(|t| t.is(&here, id) && !t.is_draft()).map(crate::tabs::Tab::uid).collect();
    for uid in tabs {
        App::close_tab_animated(s, &uid, tx);
    }
    s.fetch_info(id);
}
