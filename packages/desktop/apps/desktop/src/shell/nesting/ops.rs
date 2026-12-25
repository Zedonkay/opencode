//! The server writes behind nesting and moving: `metadata.nest` (read-modify-write, as the server
//! replaces the whole metadata object) and `POST /api/session/:id/move` for a session and the
//! sessions nested under it.

use opencode_kit::model::nest::{self, Nest};
use rune::Tx;

use crate::App;
use crate::jobs::Apply;

/// Writes `nest` into session `id`'s metadata on the window's server. The sidebar shows it at
/// once; the server's answer (or its `session.metadata.updated`) settles it.
pub(super) fn set_nest(s: &mut App, id: &str, nest: Option<Nest>) {
    if let Some(idx) = s.session_index(id) {
        let local = nest.clone();
        s.write_session_meta_at(idx, |i| i.set_nest(local));
    }
    let id = id.to_owned();
    s.job_async(move |srv| async move {
        let done = srv.set_nest(&id, nest.as_ref()).await;
        Box::new(move |s: &mut App, _tx: &mut Tx| {
            if let Err(e) = done {
                crate::status_toast::failed_wire(s, "Couldn't change the session's nesting", &e);
            }
            s.fetch_info(&id);
        }) as Apply
    });
}

/// Moves session `id`, and every session shown nested under it, to `directory` (project `name`).
pub(super) fn move_tree(s: &mut App, id: &str, directory: &str, name: &str) {
    let mut ids = vec![id.to_owned()];
    ids.extend(nest::descendants(rune::Tracked::untracked(&s.sessions), id).into_iter().map(str::to_owned));
    let (directory, name) = (directory.to_owned(), name.to_owned());
    s.job_async(move |srv| async move {
        let mut failed = None;
        for sid in &ids {
            if let Err(e) = srv.move_session(sid, &directory).await {
                failed.get_or_insert(e);
            }
        }
        Box::new(move |s: &mut App, _tx: &mut Tx| {
            match failed {
                Some(e) => crate::status_toast::failed_wire(s, "Couldn't move the session", &e),
                None if ids.len() > 1 => crate::status_toast::succeed(s, format!("Moved {} sessions", ids.len()), format!("to {name}")),
                None => crate::status_toast::succeed(s, "Moved the session", format!("to {name}")),
            }
            for sid in &ids {
                s.fetch_info(sid);
            }
        }) as Apply
    });
}
