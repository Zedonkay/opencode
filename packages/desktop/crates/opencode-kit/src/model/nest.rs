//! ishayu fork: sessions nested by the user, kept in session metadata (`metadata.nest`), the
//! contract the `session-nesting` server plugin shares (see `packages/desktop/FORK.md`):
//!
//! - `{"parent": "<sessionID>", "mode": "wake" | "quiet"}`: the user nested the session under `parent`.
//! - `{"detached": true}`: a subagent shown at the top level although the server gives it a parent.
//!
//! [`SessionInfo::parent`] stays the server's `parentID`, which the rest of the app reads as "is a
//! subagent" (archive, notifications, costs, the composer). Only the sidebar shows
//! [`SessionInfo::display_parent`].

use rustc_hash::{FxHashMap, FxHashSet};
use serde::de::IgnoredAny;
use serde_json::{Map, Value};

use super::parse::lenient::{Atom, KeyStr, map_visitor};
use super::{SessionCold, SessionInfo};
use crate::client::{Server, encode_component};
use crate::wire_error::WireError;

/// The metadata key.
pub const KEY: &str = "nest";

/// How a nested session's turns reach its parent (the server plugin's business).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NestMode {
    /// Each finished turn starts a turn in the parent.
    #[default]
    Wake,
    /// The parent reads the update on its next turn.
    Quiet,
}

impl NestMode {
    /// Anything but `"quiet"` wakes, as the server plugin reads it.
    pub fn parse(raw: Option<&str>) -> Self {
        if raw == Some("quiet") { Self::Quiet } else { Self::Wake }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wake => "wake",
            Self::Quiet => "quiet",
        }
    }

    pub const fn other(self) -> Self {
        match self {
            Self::Wake => Self::Quiet,
            Self::Quiet => Self::Wake,
        }
    }
}

/// A session's `metadata.nest`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Nest {
    Under { parent: Box<str>, mode: NestMode },
    Detached,
}

impl Nest {
    /// `metadata.nest` as the server sends it; a parent wins over `detached`.
    pub fn parse(v: &Value) -> Option<Nest> {
        match v["parent"].as_str().filter(|p| !p.is_empty()) {
            Some(parent) => Some(Nest::Under { parent: Box::from(parent), mode: NestMode::parse(v["mode"].as_str()) }),
            None => (v["detached"].as_bool() == Some(true)).then_some(Nest::Detached),
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Nest::Under { parent, mode } => serde_json::json!({ "parent": &**parent, "mode": mode.as_str() }),
            Nest::Detached => serde_json::json!({ "detached": true }),
        }
    }

    pub fn parent(&self) -> Option<&str> {
        match self {
            Nest::Under { parent, .. } => Some(parent),
            Nest::Detached => None,
        }
    }

    pub fn mode(&self) -> Option<NestMode> {
        match self {
            Nest::Under { mode, .. } => Some(*mode),
            Nest::Detached => None,
        }
    }
}

/// `cold` carrying `nest` too (the parsers' last step).
pub(in crate::model) fn with_nest(cold: Option<Box<SessionCold>>, nest: Option<Nest>) -> Option<Box<SessionCold>> {
    let Some(nest) = nest else { return cold };
    let mut cold = cold.unwrap_or_default();
    cold.rare.get_or_insert_with(Default::default).nest = Some(Box::new(nest));
    Some(cold)
}

/// The streaming decoder's `metadata`: only its `nest`.
pub(in crate::model) struct WireMetadata(pub(in crate::model) Option<Nest>);

map_visitor!('de, WireMetadata, WireMetadata(None), |map| {
    let mut nest = None;
    while let Some(k) = map.next_key::<KeyStr<'de>>()? {
        if &*k == KEY {
            nest = map.next_value::<WireNest>()?.0;
        } else {
            map.next_value::<IgnoredAny>()?;
        }
    }
    Ok(WireMetadata(nest))
});

struct WireNest(Option<Nest>);

map_visitor!('de, WireNest, WireNest(None), |map| {
    let (mut parent, mut mode, mut detached) = (None, NestMode::Wake, false);
    while let Some(k) = map.next_key::<KeyStr<'de>>()? {
        match &*k {
            "parent" => parent = map.next_value::<Atom<'de>>()?.into_boxed_str().filter(|p| !p.is_empty()),
            "mode" => mode = NestMode::parse(map.next_value::<Atom<'de>>()?.as_str()),
            "detached" => detached = map.next_value::<Atom<'de>>()?.as_bool() == Some(true),
            _ => {
                map.next_value::<IgnoredAny>()?;
            }
        }
    }
    Ok(WireNest(match parent {
        Some(parent) => Some(Nest::Under { parent, mode }),
        None => detached.then_some(Nest::Detached),
    }))
});

impl SessionInfo {
    #[inline]
    pub fn nest(&self) -> Option<&Nest> {
        self.cold.as_deref()?.rare.as_deref()?.nest.as_deref()
    }

    pub fn set_nest(&mut self, nest: Option<Nest>) {
        match nest {
            Some(nest) => {
                let cold = self.cold.get_or_insert_with(Default::default);
                cold.rare.get_or_insert_with(Default::default).nest = Some(Box::new(nest));
            }
            None => {
                let Some(cold) = self.cold.as_deref_mut() else { return };
                if let Some(rare) = cold.rare.as_deref_mut() {
                    rare.nest = None;
                    if rare.is_empty() {
                        cold.rare = None;
                    }
                }
                if cold.is_empty() {
                    self.cold = None;
                }
            }
        }
    }

    /// The parent the sidebar shows it under: the user's, none when detached, else the server's.
    pub fn display_parent(&self) -> Option<&str> {
        match self.nest() {
            Some(nest) => nest.parent(),
            None => self.parent.as_deref(),
        }
    }

    /// A subagent "Show subagents" governs: the server's child, neither detached nor nested by the user.
    #[inline]
    pub fn plain_subagent(&self) -> bool {
        self.parent.is_some() && self.nest().is_none()
    }

    /// What Detach to top level writes: `detached` for the server's child, no `nest` otherwise.
    pub fn detached_nest(&self) -> Option<Nest> {
        self.parent.is_some().then_some(Nest::Detached)
    }
}

/// Every session under `id` (its children, theirs, ...) by [`SessionInfo::display_parent`].
pub fn descendants<'a>(sessions: &'a [SessionInfo], id: &str) -> FxHashSet<&'a str> {
    let mut children: FxHashMap<&str, Vec<&str>> = FxHashMap::default();
    for s in sessions {
        if let Some(parent) = s.display_parent() {
            children.entry(parent).or_default().push(s.id.as_str());
        }
    }
    let mut out = FxHashSet::default();
    let mut stack: Vec<&str> = children.get(id).cloned().unwrap_or_default();
    while let Some(cur) = stack.pop() {
        if cur != id && out.insert(cur) {
            stack.extend(children.get(cur).into_iter().flatten().copied());
        }
    }
    out
}

/// Whether nesting `child` under `parent` would loop: under itself or under one of its own descendants.
pub fn would_cycle(sessions: &[SessionInfo], child: &str, parent: &str) -> bool {
    child == parent || descendants(sessions, child).contains(parent)
}

/// The sessions `id` can be nested under: the same project's, not archived, not a plain subagent,
/// neither itself nor one of its descendants, most recently active first, at most `limit`.
pub fn candidates<'a>(sessions: &'a [SessionInfo], id: &str, limit: usize) -> Vec<&'a SessionInfo> {
    let Some(me) = sessions.iter().find(|s| s.id.as_str() == id) else { return Vec::new() };
    let below = descendants(sessions, id);
    let mut out: Vec<&SessionInfo> = sessions
        .iter()
        .filter(|s| s.id.as_str() != id && s.project == me.project && !s.is_archived() && !s.plain_subagent() && !below.contains(s.id.as_str()))
        .collect();
    out.sort_unstable_by(|a, b| b.active_ms().cmp(&a.active_ms()).then_with(|| a.id.as_str().cmp(b.id.as_str())));
    out.truncate(limit);
    out
}

/// `metadata` with `nest` set (or removed) and every other key kept: an update replaces the whole object.
pub fn with_nest_metadata(metadata: Value, nest: Option<&Nest>) -> Value {
    let mut map = match metadata {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    match nest {
        Some(nest) => {
            map.insert(KEY.to_owned(), nest.to_value());
        }
        None => {
            map.remove(KEY);
        }
    }
    Value::Object(map)
}

impl Server {
    /// Sets (or clears) `session`'s `metadata.nest`: reads its metadata, changes only `nest`, writes it back.
    pub fn set_nest(&self, session: &str, nest: Option<&Nest>) -> Result<(), WireError> {
        let v = self.get(&format!("/api/session/{}", encode_component(session)))?;
        let info = v.get("data").unwrap_or(&v);
        self.set_metadata(session, with_nest_metadata(info["metadata"].clone(), nest))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::model::parse_session;

    fn session(id: &str, parent: Option<&str>, nest: Value, updated: i64) -> SessionInfo {
        parse_session(&json!({
            "id": id,
            "parentID": parent,
            "projectID": "proj",
            "title": id,
            "time": { "created": 1, "updated": updated },
            "metadata": { "other": 1, "nest": nest },
        }))
    }

    fn wire(v: &Value) -> SessionInfo {
        SessionInfo::parse_session_bytes(v.to_string().as_bytes()).unwrap().unwrap()
    }

    #[test]
    fn nest_parses_to_display_parent() {
        let cases = [
            (None, json!({ "parent": "p", "mode": "quiet" }), Some("p"), Some(NestMode::Quiet)),
            (None, json!({ "parent": "p" }), Some("p"), Some(NestMode::Wake)),
            (Some("real"), json!({ "parent": "p", "mode": "wake" }), Some("p"), Some(NestMode::Wake)),
            (Some("real"), json!({ "detached": true }), None, None),
            (Some("real"), Value::Null, Some("real"), None),
            (None, Value::Null, None, None),
            (Some("real"), json!({ "parent": "", "detached": false }), Some("real"), None),
        ];
        for (parent, nest, shown, mode) in cases {
            let v = json!({ "id": "s", "parentID": parent, "metadata": { "nest": nest } });
            for info in [parse_session(&v), wire(&v), wire(&json!({ "data": v }))] {
                assert_eq!(info.display_parent(), shown, "{v}");
                assert_eq!(info.nest().and_then(Nest::mode), mode, "{v}");
                assert_eq!(info.parent.as_deref(), parent, "the server's parent stays: {v}");
            }
        }
        let list = SessionInfo::parse_sessions_bytes(json!({ "data": [{ "id": "s", "metadata": { "nest": { "detached": true } } }] }).to_string().as_bytes()).unwrap();
        assert_eq!(list[0].nest(), Some(&Nest::Detached));
    }

    #[test]
    fn subagent_kinds() {
        assert!(session("a", Some("r"), Value::Null, 0).plain_subagent());
        assert!(!session("a", Some("r"), json!({ "detached": true }), 0).plain_subagent());
        assert!(!session("a", None, json!({ "parent": "p" }), 0).plain_subagent());
        assert_eq!(session("a", Some("r"), Value::Null, 0).detached_nest(), Some(Nest::Detached));
        assert_eq!(session("a", None, json!({ "parent": "p" }), 0).detached_nest(), None);
    }

    #[test]
    fn set_nest_keeps_other_rare_fields() {
        let mut info = session("a", None, Value::Null, 0);
        assert!(info.cold.is_none());
        info.set_revert(Some("m".into()));
        info.set_nest(Some(Nest::Detached));
        info.set_nest(None);
        assert_eq!(info.revert(), Some("m"));
        info.set_revert(None);
        assert!(info.cold.is_none());
    }

    #[test]
    fn cycles() {
        // a <- b (by the user) <- c (the server's child); d alone.
        let list = vec![
            session("a", None, Value::Null, 1),
            session("b", None, json!({ "parent": "a" }), 2),
            session("c", Some("b"), Value::Null, 3),
            session("d", None, Value::Null, 4),
        ];
        assert!(would_cycle(&list, "a", "a"));
        assert!(would_cycle(&list, "a", "b"));
        assert!(would_cycle(&list, "a", "c"));
        assert!(would_cycle(&list, "b", "c"));
        assert!(!would_cycle(&list, "c", "a"));
        assert!(!would_cycle(&list, "a", "d"));
        assert!(!would_cycle(&list, "d", "c"));
        // A loop already in the data neither hangs nor allows more.
        let looped = vec![session("x", None, json!({ "parent": "y" }), 1), session("y", None, json!({ "parent": "x" }), 1)];
        assert!(would_cycle(&looped, "x", "y"));
    }

    #[test]
    fn candidate_parents() {
        let mut other = session("o", None, Value::Null, 99);
        other.project = crate::model::intern_project("elsewhere");
        let mut archived = session("z", None, Value::Null, 98);
        archived.set_archived(crate::model::OptTimestamp::some(5));
        let list = vec![
            session("me", None, Value::Null, 10),
            session("kid", None, json!({ "parent": "me" }), 50),
            session("grandkid", Some("kid"), Value::Null, 51),
            session("sub", Some("x"), Value::Null, 60),
            session("detached", Some("x"), json!({ "detached": true }), 40),
            session("old", None, Value::Null, 5),
            session("new", None, Value::Null, 30),
            other,
            archived,
        ];
        let ids: Vec<&str> = candidates(&list, "me", 15).iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["detached", "new", "old"]);
        let ids: Vec<&str> = candidates(&list, "me", 2).iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["detached", "new"]);
        // The kid may go under anything but itself and its own descendants.
        let ids: Vec<&str> = candidates(&list, "kid", 15).iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["detached", "new", "me", "old"]);
        assert!(candidates(&list, "missing", 15).is_empty());
    }

    #[test]
    fn metadata_read_modify_write() {
        let md = json!({ "keep": [1], "nest": { "detached": true } });
        let set = with_nest_metadata(md.clone(), Some(&Nest::Under { parent: "p".into(), mode: NestMode::Quiet }));
        assert_eq!(set, json!({ "keep": [1], "nest": { "parent": "p", "mode": "quiet" } }));
        assert_eq!(with_nest_metadata(md, None), json!({ "keep": [1] }));
        assert_eq!(with_nest_metadata(Value::Null, Some(&Nest::Detached)), json!({ "nest": { "detached": true } }));
    }
}
