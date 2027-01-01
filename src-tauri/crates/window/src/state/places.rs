//! A chat ID has meaning only within its catalog: a place on This PC is the
//! ID alone, one in an environment names the environment as well. No text
//! from a chat can select a target.
use super::{Peek, WindowState};
use crate::identity::{EnvironmentId, Target};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Place {
    Local(String),
    Guest { environment: EnvironmentId, chat: String },
}

impl From<&str> for Place {
    fn from(id: &str) -> Self {
        Self::Local(id.to_owned())
    }
}
impl From<&String> for Place {
    fn from(id: &String) -> Self {
        Self::Local(id.clone())
    }
}
impl From<String> for Place {
    fn from(id: String) -> Self {
        Self::Local(id)
    }
}
impl From<&Place> for Place {
    fn from(p: &Place) -> Self {
        p.clone()
    }
}

impl Place {
    pub fn new(target: &Target, id: &str) -> Self {
        match target {
            Target::ThisPc => id.into(),
            Target::Docker(environment) => Self::Guest { environment: environment.clone(), chat: id.into() },
        }
    }
    pub fn id(&self) -> &str {
        match self {
            Self::Local(id) | Self::Guest { chat: id, .. } => id,
        }
    }
    pub fn local(&self) -> Option<&str> {
        match self {
            Self::Local(id) => Some(id),
            Self::Guest { .. } => None,
        }
    }
    pub fn target(&self) -> Target {
        match self {
            Self::Local(_) => Target::ThisPc,
            Self::Guest { environment, .. } => Target::Docker(environment.clone()),
        }
    }
}

impl WindowState {
    /// Takes away the places of chats that `guest`, the environment's list as
    /// just read, no longer has.
    pub(crate) fn prune(&mut self, environment: &EnvironmentId, guest: &Self) -> bool {
        let target = Target::Docker(environment.clone());
        self.clear_places(|p| p.target() == target && guest.find(p.id()).is_none())
    }

    /// For the tests and the pictures: the chats `guest` seats on boards of its
    /// own put beside this window's, as a person puts them there. A board grows
    /// to hold them, to four panes at most.
    #[cfg(any(test, feature = "shots"))]
    pub(crate) fn seat_guest(&mut self, target: &Target, guest: &Self) {
        let active = self.seat(self.active_pane).cloned();
        for (dst, src) in self.boards.iter_mut().zip(&guest.boards) {
            let theirs: Vec<_> = src.seated().iter().filter_map(Place::local).map(|id| Place::new(target, id)).collect();
            let live: Vec<_> = dst.seated().into_iter().chain(theirs).collect();
            let size = dst.layout().max(live.len());
            if size > 4 {
                continue;
            }
            let slots = &mut dst.slots[size - 1][..size];
            let missing: Vec<_> = live.into_iter().filter(|p| !slots.iter().flatten().any(|q| q == p)).collect();
            for (slot, place) in slots.iter_mut().filter(|s| s.is_none()).zip(missing) {
                *slot = Some(place);
            }
            dst.layout = size as u8;
        }
        if let Some(i) = active.and_then(|p| self.pane_of(p)) {
            self.active_pane = i;
        }
    }

    /// A complete registry also covers places loaded after a removal.
    pub(crate) fn retain_registered(&mut self, registered: &[EnvironmentId]) -> bool {
        let missing: std::collections::HashSet<_> = self
            .new_chat
            .last_environment
            .iter()
            .chain(self.boards.iter().flat_map(|b| b.slots.iter().flatten().flatten()).filter_map(|place| match place {
                Place::Guest { environment, .. } => Some(environment),
                _ => None,
            }))
            .filter(|id| !registered.contains(id))
            .cloned()
            .collect();
        for id in &missing {
            self.forget_target(&Target::Docker(id.clone()));
        }
        !missing.is_empty()
    }

    /// Removal leaves the other targets' panes, sizes and focus alone.
    pub(crate) fn forget_target(&mut self, target: &Target) -> bool {
        let Target::Docker(id) = target else { return false };
        let mut changed = false;
        if self.new_chat.last_environment.as_ref() == Some(id) {
            self.new_chat.last_environment = None;
            changed = true;
        }
        if matches!(&self.peek, Some(Peek::Vacant(t)) if t == target) {
            self.peek = None;
            changed = true;
        }
        self.clear_places(|p| p.target() == *target) || changed
    }

    fn clear_places(&mut self, remove: impl Fn(&Place) -> bool) -> bool {
        let mut changed = false;
        if self.peeked_chat().is_some_and(&remove) {
            self.peek = None;
            changed = true;
        }
        for slot in self.boards.iter_mut().flat_map(|b| b.slots.iter_mut().flatten()) {
            if slot.as_ref().is_some_and(&remove) {
                *slot = None;
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn environment(digit: &str) -> EnvironmentId {
        EnvironmentId::try_from(digit.repeat(32)).unwrap()
    }

    #[test]
    fn mixed_places_read_back_and_go_with_their_chat_or_environment() {
        let (a, b) = (environment("a"), environment("b"));
        let guest = crate::demo::chats_state(1, true);
        let mut native = crate::demo::chats_state(1, true);
        for id in [&a, &b] {
            native.seat_guest(&Target::Docker(id.clone()), &guest);
        }
        native.boards[1].slots[3][2] = Some(Place::new(&Target::Docker(a.clone()), "c-codex"));
        native.active_pane = 1;
        let (mut again, lost) = WindowState::read(&serde_json::from_str(&native.to_text()).unwrap()).unwrap();
        assert!(!lost.any());
        assert_eq!(again, native);
        assert_eq!(again.layout(), 3);
        assert_eq!(again.home_chat(), Some(&Place::new(&Target::Docker(a.clone()), "c-parser")));
        assert!(!again.prune(&a, &guest), "it lists them all");
        let mut fewer = guest.clone();
        for folder in &mut fewer.folders {
            folder.chats.retain(|c| c.id != "c-codex");
        }
        assert!(again.prune(&a, &fewer));
        assert_eq!(again.boards[1].slots[3][2], None);
        assert!(again.retain_registered(std::slice::from_ref(&b)));
        assert!(!again.retain_registered(std::slice::from_ref(&b)));
        assert_eq!(again.layout(), 3);
        assert_eq!(again.seat(0).unwrap().target(), Target::ThisPc);
        assert!(again.seat(1).is_none());
        assert_eq!(again.seat(2).unwrap().target(), Target::Docker(b));
    }

    #[test]
    fn damaged_slots_do_not_discard_neighbors_or_route_a_guest_as_local() {
        let mut v = serde_json::to_value(crate::demo::chats_state(2, true)).unwrap();
        v["boards"][0]["slots"][1][1] = json!({"environment":"bad","chat":"c-parser"});
        let (s, lost) = WindowState::read(&v).unwrap();
        assert!(lost.boards);
        assert!(s.seat(1).is_none());
        assert_eq!(s.seat(0).unwrap().id(), "c-parser");
        assert!(s.find("c-codex").is_some());
        assert!(WindowState::read(&json!("unreadable")).is_none());
    }
}
