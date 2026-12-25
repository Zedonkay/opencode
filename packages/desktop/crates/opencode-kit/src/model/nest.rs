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
    pub async fn set_nest(&self, session: &str, nest: Option<&Nest>) -> Result<(), WireError> {
        let v = self.get(&format!("/api/session/{}", encode_component(session))).await?;
        let info = v.get("data").unwrap_or(&v);
        self.set_metadata(session, with_nest_metadata(info["metadata"].clone(), nest)).await
    }
}
