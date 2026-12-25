//! ishayu fork: nesting sessions under other sessions and moving them between projects
//! (`packages/desktop/FORK.md`). The data is the session's `metadata.nest`
//! (`opencode_kit::model::nest`, shared with the `session-nesting` server plugin); this is the
//! app half: the parent the sidebar shows (`nav_parent`), the right-click rows (`menu`), the
//! server writes behind them (`ops`), archiving a session with the sessions nested under it
//! (`archive`) and closing a session tab archiving it (`close`).
//!
//! Upstream files reach in here only through lines marked `// ishayu: nesting` (or `// ishayu: close archives`).

pub(crate) mod archive;
pub(crate) mod close;
pub(crate) mod menu;
mod ops;

use std::hash::{Hash, Hasher};

use opencode_kit::model::SessionInfo;
use opencode_kit::model::nest::Nest;
use opencode_kit::model::OptParentId;
use serde_json::Value;

use crate::App;

/// The parent the sidebar shows `info` under: its [`SessionInfo::display_parent`], or the top
/// level when the user's chosen parent isn't listed, is archived or now belongs to another
/// project, where the sidebar couldn't show the session under it (the server's own parent keeps
/// upstream's behaviour).
pub(crate) fn shown_parent<'a>(s: &App, info: &'a SessionInfo) -> Option<&'a str> {
    shown_parent_in(info, |id| s.session_untracked(id))
}

fn shown_parent_in<'a, 'b>(info: &'a SessionInfo, get: impl Fn(&str) -> Option<&'b SessionInfo>) -> Option<&'a str> {
    let parent = info.display_parent()?;
    if info.nest().is_none() {
        return Some(parent);
    }
    get(parent).is_some_and(|p| !p.is_archived() && p.project == info.project).then_some(parent)
}

/// The navigation list's parent for `info` among one server's `sessions` (`navigation::source`).
pub(crate) fn nav_parent(info: &SessionInfo, sessions: &[SessionInfo]) -> OptParentId {
    if info.nest().is_none() {
        return info.parent.clone();
    }
    shown_parent_in(info, |id| sessions.iter().find(|i| i.id.as_str() == id)).into()
}

/// Asks for the session of every open tab on the window's server that its list doesn't hold. The
/// list is only the newest top-level sessions, so a restored tab of a subagent or an older session
/// otherwise stays unknown, and its menu has no Archive, nesting, Rename or Delete until opened.
pub(crate) fn load_open_tabs(s: &App) {
    let here = crate::servers::runtime::active(s);
    for t in rune::Tracked::untracked(&s.tabs).iter().filter(|t| !t.is_draft() && t.server == *here) {
        if s.session_untracked(&t.id).is_none() {
            s.fetch_info(&t.id);
        }
    }
}

/// Every session's `nest` into a sidebar stamp, so nesting, detaching and switching modes rebuild it.
pub(crate) fn hash_nests(sessions: &[SessionInfo], h: &mut impl Hasher) {
    for info in sessions {
        if let Some(nest) = info.nest() {
            (info.id.as_str(), nest).hash(h);
        }
    }
}

/// `session.metadata.updated`: keeps the session's `nest` in step with the server.
pub(crate) fn on_event(s: &mut App, ty: &str, data: &Value, sid: &str) -> bool {
    if ty != "session.metadata.updated" {
        return false;
    }
    let Some(idx) = s.session_index(sid) else { return false };
    let nest = Nest::parse(&data["metadata"]["nest"]);
    if rune::Tracked::untracked(&s.sessions)[idx].nest() == nest.as_ref() {
        return false;
    }
    s.write_session_meta_at(idx, |i| i.set_nest(nest));
    true
}
