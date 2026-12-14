//! Dragging a Customize session row onto another project's section (its header or its rows)
//! moves the session there, with the sessions nested under it (`ops::move_tree`). Rune's in-app
//! payload drag carries the session; the section lights while a drop would move it.
//!
//! Open tabs keep their strip's own drag, which stays inside its section; Move to project in
//! their right-click menu moves them instead (`menu`).

use opencode_kit::servers::ServerKey;
use rune::{DragPayload, El, PayloadHover, Tx, col};
use session_view::palette::Pal;

use crate::App;
use crate::view::sidebar::grouping::{Group, Kind};

/// A dragged session row.
pub(crate) struct SessionDrag {
    server: ServerKey,
    id: String,
}

/// Which section a drag is over (`step`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum DropHover {
    #[default]
    Idle,
    Over { group: String },
}

enum HoverEvent<'a> {
    Enter(&'a str),
    Leave(&'a str),
}

impl DropHover {
    /// Whether the state changed.
    fn step(&mut self, ev: HoverEvent) -> bool {
        let next = match (&*self, ev) {
            (_, HoverEvent::Enter(group)) => DropHover::Over { group: group.to_owned() },
            (DropHover::Over { group }, HoverEvent::Leave(left)) if group == left => DropHover::Idle,
            (_, HoverEvent::Leave(_)) => return false,
        };
        if *self == next {
            return false;
        }
        *self = next;
        true
    }
}

static HOVER: opencode_kernel::Slot<DropHover> = opencode_kernel::Slot::new();

/// Makes a session row draggable onto other projects' sections.
pub(crate) fn source(row: El, server: &ServerKey, id: &str) -> El {
    let (server, id) = (server.clone(), id.to_owned());
    row.on_drag_payload(move |s: &App| {
        (server == *crate::servers::runtime::active(s)).then(|| DragPayload::new(SessionDrag { server: server.clone(), id: id.clone() }))
    })
}

/// Where a drop on a section moves a session.
struct Dest {
    project: String,
    directory: String,
    name: String,
}

/// A project group of the window's server, whose folder it knows.
fn dest(s: &App, g: &Group) -> Option<Dest> {
    if g.kind != Kind::Project {
        return None;
    }
    let here = crate::servers::runtime::active(s);
    if g.server.as_deref().is_some_and(|srv| srv != here.as_str()) {
        return None;
    }
    rune::Tracked::untracked(&s.projects)
        .iter()
        .find(|p| p.id == g.id && !p.directory.is_empty())
        .map(|p| Dest { project: p.id.clone(), directory: p.directory.clone(), name: p.name.clone() })
}

/// A session of the window's server, from another project.
fn accepts(s: &App, d: &SessionDrag, project: &str) -> bool {
    d.server == *crate::servers::runtime::active(s) && s.session_untracked(&d.id).is_some_and(|i| i.project.as_str() != project)
}

/// `el` (a section's header or its rows) as a drop target for group `g`'s project; `el` as it is
/// for anything else.
pub(crate) fn target(s: &App, p: &Pal, g: Option<&Group>, el: El) -> El {
    let Some(g) = g else { return el };
    let Some(dest) = dest(s, g) else { return el };
    let key = g.key.clone();
    let over = matches!(s.kernel.slots.try_get(&HOVER), Some(DropHover::Over { group }) if *group == key);
    let mut wrap = col().key(format!("ishayu-drop-{key}")).w_full().radius(6.0).child(el);
    if over {
        wrap = wrap.fill(p.hover).border(1.0, p.accent);
    }
    let project = dest.project.clone();
    wrap.accepts_payload(move |s: &App, payload: &DragPayload| payload.downcast_ref::<SessionDrag>().is_some_and(|d| accepts(s, d, &project)))
        .on_payload_hover(move |s: &mut App, h: &PayloadHover, tx: &mut Tx| {
            let ev = if h.over() { HoverEvent::Enter(&key) } else { HoverEvent::Leave(&key) };
            let mut state = s.kernel.slots.try_untracked(&HOVER).cloned().unwrap_or_default();
            if state.step(ev) {
                *s.kernel.slots.get_or_default(&HOVER) = state;
                tx.instant();
            }
        })
        .on_payload_drop_as(move |s: &mut App, d: &SessionDrag, _at, _tx: &mut Tx| {
            if accepts(s, d, &dest.project) {
                super::ops::move_tree(s, &d.id, &dest.directory, &dest.name);
            }
        })
}
