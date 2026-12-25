//! The rows nesting and moving add to a session's right-click menu, before Delete: a tab's and a
//! side tab's (`SessionMenuHost::fork_menu_extra`) and a navigation row's (`nav_menu`):
//!
//! - Nest under ▸ (recent sessions of its project) ▸ Wake parent on each turn / Quiet (parent reads it next turn)
//! - While nested: Switch to quiet (or wake), Detach to top level
//! - A subagent: Detach to top level; a detached one: Re-attach to parent
//! - Move to project ▸ (the server's other projects)
//! - Archive (with every session nested under it; a subagent too)
//!
//! Only for sessions on the server the window works against, whose list it holds.

use opencode_kit::model::SessionInfo;
use opencode_kit::model::nest::{self, Nest, NestMode};
use rune::Tx;

use crate::App;
use crate::popup::{Item, Menu};
use crate::session_menu::{Line, Spot, Target};

/// How many sessions Nest under offers.
const CANDIDATES: usize = 15;
/// Longest title a row shows before an ellipsis.
const TITLE_CHARS: usize = 48;

const NEST: &str = "ishayu-nest:";
const MODE: &str = "ishayu-nest-mode";
const DETACH: &str = "ishayu-nest-detach";
const REATTACH: &str = "ishayu-nest-reattach";
const MOVE: &str = "ishayu-move:";
const ARCHIVE: &str = "ishayu-archive";

/// The session `t` names, when the window holds its server's list.
fn session<'a>(s: &'a App, t: &Target) -> Option<&'a SessionInfo> {
    if t.spot == Spot::Header || t.server != *crate::servers::runtime::active(s) {
        return None;
    }
    s.session_untracked(&t.id)
}

/// A row or tab on the window's server whose session the window hasn't loaded.
fn unloaded(s: &App, t: &Target) -> bool {
    t.spot != Spot::Header && !t.id.is_empty() && t.server == *crate::servers::runtime::active(s) && s.session_untracked(&t.id).is_none()
}

fn short(title: String) -> String {
    if title.chars().count() <= TITLE_CHARS {
        return title;
    }
    let cut: String = title.chars().take(TITLE_CHARS - 1).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// Recent sessions of `info`'s project it can go under, most recent first.
fn candidates<'a>(s: &'a App, info: &SessionInfo) -> Vec<&'a SessionInfo> {
    nest::candidates(rune::Tracked::untracked(&s.sessions), &info.id, usize::MAX)
        .into_iter()
        .filter(|c| !crate::view::is_automation(&c.title))
        .take(CANDIDATES)
        .collect()
}

pub(crate) fn lines(s: &App, t: &Target) -> Vec<Line> {
    let Some(info) = session(s, t) else {
        // Not loaded yet (a restored tab of a subagent or an older session): Archive still works.
        return if unloaded(s, t) { vec![Line::Extra(Item::new(ARCHIVE, "Archive"))] } else { Vec::new() };
    };
    let mut out = Vec::new();
    let parents = candidates(s, info);
    if parents.is_empty() {
        out.push(Line::Extra(Item::new(format!("{NEST}none"), "Nest under").enabled(false)));
    } else {
        let menu = parents.iter().fold(Menu::new("Nest under"), |m, p| {
            let how = Menu::new(crate::view::title_of(p))
                .item(Item::new(format!("{NEST}{}:{}", NestMode::Wake.as_str(), p.id), "Wake parent on each turn"))
                .item(Item::new(format!("{NEST}{}:{}", NestMode::Quiet.as_str(), p.id), "Quiet (parent reads it next turn)"));
            m.submenu(format!("ishayu-nest-sub:{}", p.id), short(crate::view::title_of(p)), how)
        });
        out.push(Line::Sub { id: "ishayu-nest".into(), title: "Nest under".into(), enabled: true, menu });
    }
    match info.nest() {
        Some(Nest::Under { mode, .. }) => {
            let title = match mode {
                NestMode::Wake => "Switch to quiet",
                NestMode::Quiet => "Switch to wake",
            };
            out.push(Line::Extra(Item::new(MODE, title)));
            out.push(Line::Extra(Item::new(DETACH, "Detach to top level")));
        }
        Some(Nest::Detached) => out.push(Line::Extra(Item::new(REATTACH, "Re-attach to parent"))),
        None if info.parent.is_some() => out.push(Line::Extra(Item::new(DETACH, "Detach to top level"))),
        None => {}
    }
    let here = info.project.as_str();
    let projects: Vec<&opencode_kit::model::Project> =
        rune::Tracked::untracked(&s.projects).iter().filter(|p| p.id != here && p.id != "global" && !p.directory.is_empty()).collect();
    if !projects.is_empty() {
        let menu = projects.iter().fold(Menu::new("Move to project"), |m, p| m.item(Item::new(format!("{MOVE}{}", p.id), short(p.name.clone()))));
        out.push(Line::Sub { id: "ishayu-move".into(), title: "Move to project".into(), enabled: true, menu });
    }
    if !info.is_archived() {
        out.push(Line::Extra(Item::new(ARCHIVE, "Archive")));
    }
    out
}

/// The navigation list's row menu (`navigation::row_actions::open_session_menu`) with [`lines`]
/// between separators.
pub(crate) fn nav_menu(s: &App, server: &opencode_kit::servers::ServerKey, id: &str, menu: Menu) -> Menu {
    let extra = lines(s, &Target::on(server, id, Spot::Row));
    if extra.is_empty() {
        return menu;
    }
    extra.into_iter().fold(menu.separator(), |m, line| match line {
        Line::Extra(item) => m.item(item),
        Line::Sub { id, title, enabled, menu: sub } => m.submenu_enabled(id, title, enabled, sub),
        Line::Item(_) | Line::Sep => m,
    })
    .separator()
}

/// Runs a row [`lines`] added; `false` for another id.
pub(crate) fn run(s: &mut App, t: &Target, id: &str, tx: &mut Tx) -> bool {
    if !id.starts_with("ishayu-") {
        return false;
    }
    let Some(info) = session(s, t) else {
        if id == ARCHIVE && unloaded(s, t) {
            super::archive::unloaded(s, &t.id, tx);
        }
        return true;
    };
    let sid = info.id.to_string();
    if let Some(rest) = id.strip_prefix(NEST) {
        let Some((mode, parent)) = rest.split_once(':') else { return true };
        if nest::would_cycle(rune::Tracked::untracked(&s.sessions), &sid, parent) {
            crate::status_toast::fail(s, "Can't nest there", "A session can't go under itself or a session nested under it.");
            return true;
        }
        super::ops::set_nest(s, &sid, Some(Nest::Under { parent: Box::from(parent), mode: NestMode::parse(Some(mode)) }));
    } else if id == MODE {
        if let Some(Nest::Under { parent, mode }) = info.nest() {
            let next = Nest::Under { parent: parent.clone(), mode: mode.other() };
            super::ops::set_nest(s, &sid, Some(next));
        }
    } else if id == DETACH {
        let next = info.detached_nest();
        super::ops::set_nest(s, &sid, next);
    } else if id == REATTACH {
        super::ops::set_nest(s, &sid, None);
    } else if id == ARCHIVE {
        super::archive::tree(s, &sid, tx);
    } else if let Some(project) = id.strip_prefix(MOVE)
        && let Some(p) = rune::Tracked::untracked(&s.projects).iter().find(|p| p.id == project)
    {
        let (dir, name) = (p.directory.clone(), p.name.clone());
        super::ops::move_tree(s, &sid, &dir, &name);
    }
    true
}
