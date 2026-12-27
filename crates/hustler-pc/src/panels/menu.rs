//! The player's settings on a panel: where the choice stands, what a key or the mouse does to it, and what is shown of it (VODKA's own menu draws
//! that: `larp_overlay`). What comes of a change is not done here: everything is answered with what is to be done ([`Act`]).
use std::time::{Duration, Instant};

use larp_overlay::settings::{Control, Info, Row, Setting, SettingsView, Status, Tag, Target};
use larp_overlay::{KeyHint, Limiter, Point, Vram};

use super::catalog::Kind;

/// A value stands for so long before it counts: whoever goes through many of them means the last one.
const RESTS: Duration = Duration::from_millis(450);

/// One of several values, from the least to the most.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct One {
    pub(super) of: Vec<String>,
    /// What each of them is called when it is chosen ([`Act::Set`]).
    pub(super) to: Vec<usize>,
    /// The one it is now, and the one it is if the player says nothing.
    pub(super) at: usize,
    pub(super) usual: Option<usize>,
    /// The player has said something, and how that is taken back.
    pub(super) chosen: bool,
    pub(super) back: usize,
    pub(super) kind: Kind,
}

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Is {
    One(One),
    /// A key, or a button of the mouse.
    Key(String),
    /// It does something when it is told to: what its button says.
    Does(&'static str),
    /// An environment variable says it.
    Fixed { value: String, by: &'static str },
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Item {
    pub(super) key: &'static str,
    pub(super) label: &'static str,
    pub(super) about: String,
    /// What the player should know before they choose it.
    pub(super) notice: Option<&'static str>,
    /// When a change counts.
    pub(super) when: &'static str,
    /// It was changed, and that waits for the next start.
    pub(super) waits: bool,
    pub(super) is: Is,
}

/// What stands over some items.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Head {
    /// The first item under it.
    pub(super) before: usize,
    pub(super) title: &'static str,
    pub(super) note: Option<&'static str>,
    pub(super) major: bool,
}

/// One of the menu's pages.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Leaf {
    pub(super) name: &'static str,
    pub(super) heads: Vec<Head>,
    pub(super) items: Vec<Item>,
}

/// How the game runs, at the head of the menu.
#[derive(Clone, PartialEq, Debug, Default)]
pub(super) struct Runs {
    pub(super) limiter: Option<Limiter>,
    pub(super) fps: Option<f32>,
    pub(super) vram: Option<Vram>,
}

/// What the player wants of the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Do {
    Up,
    Down,
    Left,
    Right,
    Enter,
    /// As it is if nobody says anything.
    Usual,
    Back,
    LeafBefore,
    LeafAfter,
}

/// What the mouse does over the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mouse {
    Moved,
    Pressed,
    Released,
    /// Lines of the wheel, down.
    Wheel(i32),
}

/// What comes of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Act {
    /// A setting gets another value ([`One::to`]).
    Set { key: &'static str, to: usize },
    /// A control gets a key; none: it has none any more.
    Bind { key: &'static str, to: Option<u8> },
    /// An [`Is::Does`] was told to.
    Told(&'static str),
    /// The next key is for a control, whatever it is; or not any more.
    Listen(bool),
    Close,
}

const ESCAPE: u8 = 0x1b;
const DELETE: u8 = 0x2e;

/// Where the player is on a page.
#[derive(Clone, Copy, Default)]
struct Place {
    item: usize,
    scroll: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    Slider,
    Bar,
}

pub(super) struct Menu {
    leaves: Vec<Leaf>,
    leaf: usize,
    places: Vec<Place>,
    /// The item the player is at has got another value, and nobody knows of it yet: since when.
    changed: Option<Instant>,
    listening: bool,
    /// What there is to say of the last change, and whether it went wrong.
    said: Option<(String, bool)>,
    /// The item the player is at has to be seen.
    seen: bool,
    hover: Option<Target>,
    drag: Option<Drag>,
    runs: Runs,
    /// Whether the option the player is at works; and whether something is wrong with it.
    works: Option<(String, bool)>,
    /// What the menu's own key is called.
    opens: String,
}

impl Menu {
    pub(super) fn new(leaves: Vec<Leaf>, opens: String) -> Menu {
        let places = vec![Place::default(); leaves.len()];
        let (hover, drag, runs) = (None, None, Runs::default());
        Menu { leaves, leaf: 0, places, changed: None, listening: false, said: None, seen: true, hover, drag, runs, works: None, opens }
    }

    /// The settings as they are by now. The player stays at what they were at, though others came or went.
    pub(super) fn renew(&mut self, leaves: Vec<Leaf>) {
        self.places.resize(leaves.len(), Place::default());
        for ((leaf, before), place) in leaves.iter().zip(&self.leaves).zip(&mut self.places) {
            let key = before.items.get(place.item).map(|i| i.key);
            let there = leaf.items.iter().position(|i| Some(i.key) == key);
            place.item = there.unwrap_or(place.item).min(leaf.items.len().saturating_sub(1));
        }
        self.leaves = leaves;
        self.leaf = self.leaf.min(self.leaves.len().saturating_sub(1));
        self.changed = None;
    }

    /// How the game runs by now; whether that is something else than before.
    pub(super) fn runs(&mut self, runs: Runs) -> bool {
        std::mem::replace(&mut self.runs, runs) != self.runs
    }

    /// The option the player is at, and whether it is chosen to do something.
    pub(super) fn at(&self) -> Option<(&'static str, bool)> {
        let item = self.leaves.get(self.leaf)?.items.get(self.places.get(self.leaf)?.item)?;
        Some((item.key, match &item.is {
            Is::One(one) => !one.of.get(one.at).is_some_and(|text| text.eq_ignore_ascii_case("off")),
            Is::Fixed { value, .. } => !value.eq_ignore_ascii_case("off"),
            _ => true,
        }))
    }

    /// Whether it works by now; whether that is something else than before.
    pub(super) fn works(&mut self, works: Option<(String, bool)>) -> bool {
        std::mem::replace(&mut self.works, works) != self.works
    }

    /// How it went with a change.
    pub(super) fn went(&mut self, key: &str, how: Result<(), String>) {
        let Some(item) = self.leaves.iter().flat_map(|leaf| &leaf.items).find(|item| item.key == key) else { return };
        self.said = Some(match how {
            Err(why) => (format!("{}: {why}", item.label), true),
            Ok(()) => {
                let value = match &item.is {
                    Is::One(one) => one.of.get(one.at).cloned().unwrap_or_default(),
                    Is::Key(key) => key.clone(),
                    Is::Does(_) | Is::Fixed { .. } => "done".into(),
                };
                (format!("{}: {value}", item.label), false)
            }
        });
    }

    /// Something is wrong that the player should know of.
    pub(super) fn tells(&mut self, wrong: String) {
        self.said = Some((wrong, true));
    }

    /// The next key is for a control.
    pub(super) fn listens(&self) -> bool {
        self.listening
    }

    /// The mouse has hold of something.
    pub(super) fn holds(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether a change of it counts only from the next start on.
    pub(super) fn waits(&self, key: &str) -> bool {
        self.leaves.iter().flat_map(|leaf| &leaf.items).any(|i| i.key == key && i.when == super::NEXT_START)
    }

    fn place(&mut self) -> Option<&mut Place> {
        self.places.get_mut(self.leaf)
    }

    fn item(&mut self) -> Option<&mut Item> {
        let at = self.places.get(self.leaf)?.item;
        self.leaves.get_mut(self.leaf)?.items.get_mut(at)
    }

    /// The value that nobody knows of yet, if it has stood long enough.
    pub(super) fn due(&mut self, now: Instant) -> Option<Act> {
        self.changed.filter(|&since| self.drag.is_none() && now.saturating_duration_since(since) >= RESTS)?;
        self.settle()
    }

    /// ... or at once.
    pub(super) fn settle(&mut self) -> Option<Act> {
        self.changed.take()?;
        let item = self.item()?;
        if let Is::One(one) = &item.is { Some(Act::Set { key: item.key, to: *one.to.get(one.at)? }) } else { None }
    }

    pub(super) fn act(&mut self, what: Do, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        if !matches!(what, Do::Left | Do::Right | Do::Enter) {
            acts.extend(self.settle());
        }
        (self.said, self.hover, self.drag, self.seen) = (None, None, None, true);
        match what {
            Do::Up | Do::Down => self.go(what == Do::Down),
            Do::LeafBefore | Do::LeafAfter => {
                let n = self.leaves.len().max(1);
                self.leaf = (self.leaf + if what == Do::LeafAfter { 1 } else { n - 1 }) % n;
            }
            Do::Back => acts.push(Act::Close),
            Do::Usual => acts.extend(self.usual()),
            Do::Left | Do::Right | Do::Enter => acts.extend(self.turn(what, now)),
        }
        acts
    }

    fn go(&mut self, down: bool) {
        let n = self.leaves.get(self.leaf).map_or(0, |leaf| leaf.items.len()).max(1);
        if let Some(place) = self.place() {
            place.item = (place.item + if down { 1 } else { n - 1 }) % n;
        }
    }

    fn usual(&mut self) -> Option<Act> {
        let item = self.item()?;
        match &item.is {
            Is::One(one) if one.chosen => Some(Act::Set { key: item.key, to: one.back }),
            _ => None,
        }
    }

    /// Something is done to the item the player is at.
    fn turn(&mut self, what: Do, now: Instant) -> Option<Act> {
        let item = self.item()?;
        let key = item.key;
        match &mut item.is {
            Is::One(one) => {
                let last = one.of.len().saturating_sub(1);
                let to = match what {
                    Do::Left => one.at.saturating_sub(1),
                    Do::Right => (one.at + 1).min(last),
                    // (Round and round, for those who have one button.)
                    _ => if one.at == last { 0 } else { one.at + 1 },
                };
                if std::mem::replace(&mut one.at, to) != to {
                    self.changed = Some(now);
                }
                None
            }
            Is::Key(_) if what == Do::Enter => {
                self.listening = true;
                Some(Act::Listen(true))
            }
            Is::Does(_) if what == Do::Enter => Some(Act::Told(key)),
            Is::Fixed { by, .. } => {
                let said = format!("{by} in the environment says it. It is not changed here.");
                self.said = Some((said, true));
                None
            }
            Is::Key(_) | Is::Does(_) => None,
        }
    }

    /// The mouse, at a place of the menu in its own units.
    pub(super) fn mouse(&mut self, at: Point, what: Mouse, now: Instant) -> Vec<Act> {
        let view = self.view();
        if let Some(drag) = self.drag {
            match drag {
                Drag::Slider => self.slides(view.slider_fraction(view.selected, at), now),
                Drag::Bar => self.scrolls(view.scroll_at(at)),
            }
            if what != Mouse::Released {
                return Vec::new();
            }
            self.drag = None;
            return if drag == Drag::Slider { self.settle().into_iter().collect() } else { Vec::new() };
        }
        if let Mouse::Wheel(lines) = what {
            self.scrolls((view.scroll + lines as f32 * 100.0).clamp(0.0, view.scroll_most()));
            return Vec::new();
        }
        let target = view.target(at);
        // (The whole control lights up, wherever on it the mouse is.)
        self.hover = match target {
            Some(Target::Slider(i, _)) => Some(Target::Slider(i, 0.0)),
            Some(Target::Scrollbar(_)) => Some(Target::Scrollbar(0.0)),
            other => other,
        };
        let Some(target) = target else { return Vec::new() };
        let mut acts = Vec::new();
        if what != Mouse::Pressed {
            return acts;
        }
        let row = match target {
            Target::Row(i) | Target::Previous(i) | Target::Next(i) | Target::Switch(i) | Target::Press(i) | Target::Slider(i, _) => Some(i),
            _ => None,
        };
        if let Some(item) = row.and_then(|row| self.item_of(row))
            && self.places.get(self.leaf).is_some_and(|p| p.item != item)
        {
            acts.extend(self.settle());
            self.said = None;
            if let Some(place) = self.place() {
                place.item = item;
            }
        }
        let hover = self.hover;
        let does = match target {
            Target::Close => Some(Do::Back),
            Target::Previous(_) => Some(Do::Left),
            Target::Next(_) => Some(Do::Right),
            Target::Switch(_) | Target::Press(_) => Some(Do::Enter),
            Target::Reset => Some(Do::Usual),
            Target::Tab(leaf) => {
                acts.extend(self.settle());
                (self.leaf, self.said) = (leaf.min(self.leaves.len().saturating_sub(1)), None);
                None
            }
            Target::Part(row) => {
                acts.extend(self.settle());
                self.said = None;
                // (The first option of the group is the chosen one, so that the keys go on from there.)
                let first = self.rows().1.iter().skip(row).find_map(|i| *i);
                let scroll = view.scroll_to_part(row);
                if let (Some(item), Some(place)) = (first, self.place()) {
                    (place.item, place.scroll) = (item, scroll);
                }
                None
            }
            Target::Slider(_, fraction) => {
                self.drag = Some(Drag::Slider);
                self.slides(fraction, now);
                None
            }
            Target::Scrollbar(scroll) => {
                self.drag = Some(Drag::Bar);
                self.scrolls(scroll);
                None
            }
            Target::Row(_) => None,
        };
        if let Some(does) = does {
            acts.extend(self.act(does, now));
            // (What was clicked on is seen already.)
            (self.hover, self.seen) = (hover, false);
        }
        acts
    }

    fn scrolls(&mut self, to: f32) {
        if let Some(place) = self.place() {
            place.scroll = to;
        }
    }

    fn slides(&mut self, fraction: f32, now: Instant) {
        if let Some(Item { is: Is::One(one), .. }) = self.item() {
            let to = (fraction * one.of.len().saturating_sub(1) as f32).round() as usize;
            if std::mem::replace(&mut one.at, to) != to {
                self.changed = Some(now);
            }
        }
    }

    /// The key that was waited for: a key's or a mouse button's number.
    pub(super) fn heard(&mut self, vk: u8) -> Vec<Act> {
        self.listening = false;
        let mut acts = vec![Act::Listen(false)];
        match (self.item().map(|item| item.key), vk) {
            (_, ESCAPE) => self.said = Some(("Rebind cancelled.".into(), false)),
            (Some(key), DELETE) => acts.push(Act::Bind { key, to: None }),
            (Some(key), vk) => acts.push(Act::Bind { key, to: Some(vk) }),
            (None, _) => {}
        }
        acts
    }

    /// Which item a row of the list is.
    fn item_of(&self, row: usize) -> Option<usize> {
        self.rows().1.get(row).copied().flatten()
    }

    /// The rows of the page, and the item each of them is.
    fn rows(&self) -> (Vec<Row>, Vec<Option<usize>>) {
        let (mut rows, mut items) = (Vec::new(), Vec::new());
        let Some(leaf) = self.leaves.get(self.leaf) else { return (rows, items) };
        let here = self.places.get(self.leaf).map(|p| p.item);
        for i in 0..=leaf.items.len() {
            for head in leaf.heads.iter().filter(|h| h.before == i) {
                rows.push(Row::Heading { title: head.title.into(), note: head.note.map(Into::into), major: head.major });
                items.push(None);
            }
            if let Some(item) = leaf.items.get(i) {
                rows.push(Row::Setting(item.row(self.listening && here == Some(i))));
                items.push(Some(i));
            }
        }
        (rows, items)
    }

    pub(super) fn view(&mut self) -> SettingsView {
        let (rows, items) = self.rows();
        let place = self.places.get(self.leaf).copied().unwrap_or_default();
        let selected = items.iter().position(|&i| i == Some(place.item)).unwrap_or_default();
        let item = self.leaves.get(self.leaf).and_then(|leaf| leaf.items.get(place.item));
        let status = if self.listening {
            Some(Status { text: "Press a key or a mouse button.".into(), problem: false })
        } else {
            // (What went wrong with a change comes first; else whether the option works.)
            let said = self.said.clone().filter(|s| s.1).or_else(|| self.works.clone()).or_else(|| self.said.clone());
            said.map(|(text, problem)| Status { text, problem })
        };
        let hint = |keys: &[&str], action: &str| KeyHint { keys: keys.iter().map(|k| (*k).into()).collect(), action: action.into() };
        let hints = if self.listening {
            vec![hint(&["Esc"], "Cancel"), hint(&["Delete"], "Clear")]
        } else {
            vec![hint(&["↑", "↓"], "Move"), hint(&["←", "→"], "Change"), hint(&["Tab"], "Next tab"), hint(&[&self.opens], "Hide")]
        };
        let mut view = SettingsView {
            version: String::new(),
            tabs: self.leaves.iter().map(|leaf| leaf.name.into()).collect(),
            tab: self.leaf,
            split: self.leaves.iter().map(|leaf| leaf.heads.len() > 1).collect(),
            limiter: self.runs.limiter.clone(),
            fps: self.runs.fps,
            vram: self.runs.vram.clone(),
            rows,
            selected,
            scroll: place.scroll,
            info: item.map(Item::info).unwrap_or_default(),
            status,
            hints,
            hover: self.hover,
        };
        view.scroll = view.scroll.min(view.scroll_most());
        if std::mem::take(&mut self.seen) {
            view.scroll = view.scroll_to(selected);
        }
        self.scrolls(view.scroll);
        view
    }
}

impl Item {
    fn row(&self, listening: bool) -> Setting {
        let mut changed = false;
        let control = match &self.is {
            Is::One(one) => {
                let value = one.of.get(one.at).cloned().unwrap_or_default();
                changed = one.chosen && one.usual != Some(one.at) || !one.chosen && one.usual.is_some_and(|usual| usual != one.at);
                match one.kind {
                    Kind::Switch => Control::Switch(one.at == 1),
                    Kind::Slider => Control::Slider { value, fraction: one.at as f32 / one.of.len().saturating_sub(1).max(1) as f32 },
                    Kind::Stepper => Control::Stepper { value, index: one.at, count: one.of.len() },
                }
            }
            Is::Key(key) => Control::Key { text: if listening { "Press a key".into() } else { key.clone() }, listening },
            Is::Does(what) => Control::Button((*what).into()),
            Is::Fixed { value, .. } => Control::Fixed(value.clone()),
        };
        let tag: Option<Tag> = match &self.is {
            Is::Fixed { .. } => Some("Environment".into()),
            _ if self.waits => Some("Next start".into()),
            _ => None,
        };
        Setting { label: self.label.into(), control, changed, tag }
    }

    fn info(&self) -> Info {
        let mut info = Info { title: self.label.into(), notice: self.notice.map(Into::into), about: self.about.clone(), ..Info::default() };
        match &self.is {
            Is::Fixed { by, .. } => info.about = format!("{} The environment variable {by} fixes this value.", self.about),
            Is::Does(_) => {}
            Is::Key(_) => info.facts.push(("Applies".into(), self.when.into())),
            Is::One(one) => {
                info.facts.push(("Applies".into(), self.when.into()));
                info.facts.push(("Default".into(), one.usual.and_then(|usual| one.of.get(usual)).cloned().unwrap_or_else(|| "Game".into())));
                info.reset = one.chosen;
            }
        }
        info
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &'static str, is: Is) -> Item {
        Item { key, label: key, about: format!("about {key}"), notice: None, when: "Now", waits: false, is }
    }

    /// Values 0 to `n`, which are called 1 to `n`; the usual one is 1.
    fn one(key: &'static str, n: usize, kind: Kind) -> Item {
        let one = One { of: (0..n).map(|i| format!("{key}{i}")).collect(), to: (1..=n).collect(), at: 1, usual: Some(1), chosen: true, back: 0, kind };
        item(key, Is::One(one))
    }

    fn menu() -> Menu {
        let keys = vec![item("Jump", Is::Key("Space".into())), item("back", Is::Does("Reset")), item("set", Is::Fixed { value: "on".into(), by: "LARP_SET" })];
        let mut many: Vec<Item> = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o"].map(|k| one(k, 4, Kind::Stepper)).into();
        many.push(one("slide", 11, Kind::Slider));
        let head = |before, title| Head { before, title, note: None, major: false };
        let heads = vec![head(0, "First"), head(2, "Second")];
        Menu::new(vec![Leaf { name: "Picture", heads, items: many }, Leaf { name: "Keys", heads: Vec::new(), items: keys }], "F10".into())
    }

    fn value(m: &mut Menu) -> usize {
        let Is::One(one) = &m.item().unwrap().is else { panic!("not one of several") };
        one.at
    }

    #[test]
    fn a_value_counts_once_it_stands_or_the_player_goes_on() {
        let (mut m, t) = (menu(), Instant::now());
        let later = |ms| t + Duration::from_millis(ms);
        assert_eq!(m.act(Do::Right, t), []);
        assert_eq!(m.act(Do::Right, later(200)), []);
        assert_eq!((m.changed.is_some(), value(&mut m)), (true, 3));
        assert_eq!(m.due(later(400)), None, "not that long since the last key");
        assert_eq!(m.due(later(700)), Some(Act::Set { key: "a", to: 4 }));
        assert_eq!((m.due(later(9000)), m.changed.is_some()), (None, false));
        // It ends there, though a button goes round; and whoever goes on has made up their mind.
        assert_eq!(m.act(Do::Right, later(1000)), []);
        assert_eq!((m.changed, value(&mut m)), (None, 3));
        assert_eq!(m.act(Do::Enter, later(1100)), []);
        assert_eq!(value(&mut m), 0);
        assert_eq!(m.act(Do::Down, later(1200)), [Act::Set { key: "a", to: 1 }]);
        assert_eq!(m.act(Do::Left, later(1300)), []);
        assert_eq!(m.act(Do::Back, later(1400)), [Act::Set { key: "b", to: 1 }, Act::Close]);
        assert_eq!(m.act(Do::Usual, later(1500)), [Act::Set { key: "b", to: 0 }]);
    }

    #[test]
    fn the_player_stays_at_what_they_were_at() {
        let (mut m, t) = (menu(), Instant::now());
        m.act(Do::Down, t);
        m.act(Do::Down, t);
        assert_eq!(m.item().unwrap().key, "c");
        let mut fewer = menu().leaves;
        fewer[0].items.remove(0);
        m.renew(fewer.clone());
        assert_eq!(m.item().unwrap().key, "c", "though one before it went");
        fewer[0].items.truncate(1);
        m.renew(fewer);
        assert_eq!(m.item().unwrap().key, "b");
        m.renew(Vec::new());
        assert!(m.item().is_none() && m.act(Do::Down, t).is_empty() && m.act(Do::Right, t).is_empty());
        m.view();
    }

    #[test]
    fn the_list_goes_along_and_has_its_headings() {
        let (mut m, t) = (menu(), Instant::now());
        let view = m.view();
        assert_eq!((view.rows.len(), view.selected, view.scroll), (18, 1, 0.0));
        assert!(matches!(&view.rows[3], Row::Heading { title, .. } if title == "Second"));
        m.act(Do::Up, t);
        let view = m.view();
        assert_eq!((m.item().unwrap().key, view.selected), ("slide", 17));
        assert!(view.scroll > 0.0 && view.scroll <= view.scroll_most());
        // The wheel moves the list, not the player.
        m.mouse(Point::new(300.0, 300.0), Mouse::Wheel(-3), t);
        assert!(m.view().scroll < view.scroll && m.item().unwrap().key == "slide");
    }

    /// The middle of what the menu says is there, by looking for it.
    fn find(m: &mut Menu, wanted: impl Fn(Target) -> bool) -> Point {
        let view = m.view();
        let all = (0..136).flat_map(|y| (0..212).map(move |x| Point::new(x as f32 * 5.0 + 2.0, y as f32 * 5.0 + 2.0)));
        let there: Vec<_> = all.filter(|&at| view.target(at).is_some_and(&wanted)).collect();
        there[there.len() / 2]
    }

    #[test]
    fn the_mouse_does_what_it_is_on() {
        let (mut m, t) = (menu(), Instant::now());
        let next = find(&mut m, |t| t == Target::Next(4));
        assert_eq!(m.mouse(next, Mouse::Moved, t), []);
        assert_eq!((m.item().unwrap().key, m.hover), ("a", Some(Target::Next(4))), "looking is not choosing");
        assert_eq!(m.mouse(next, Mouse::Pressed, t), []);
        assert_eq!((m.item().unwrap().key, value(&mut m)), ("c", 2));
        let tab = find(&mut m, |t| t == Target::Tab(1));
        assert_eq!(m.mouse(tab, Mouse::Pressed, t), [Act::Set { key: "c", to: 3 }]);
        let press = find(&mut m, |t| t == Target::Press(0));
        assert_eq!(m.mouse(press, Mouse::Pressed, t), [Act::Listen(true)]);
        m.heard(ESCAPE);
        let close = find(&mut m, |t| t == Target::Close);
        assert_eq!(m.mouse(close, Mouse::Pressed, t), [Act::Close]);
        // A slider follows the mouse until it is let go.
        m.act(Do::LeafAfter, t);
        m.places[0].item = 15;
        m.seen = true;
        let slider = find(&mut m, |t| matches!(t, Target::Slider(17, _)));
        assert_eq!(m.mouse(slider, Mouse::Pressed, t), []);
        assert_eq!(m.mouse(Point::new(5000.0, 0.0), Mouse::Moved, t), []);
        assert_eq!(value(&mut m), 10);
        assert_eq!(m.due(t + RESTS * 2), None, "it is still held");
        assert_eq!(m.mouse(Point::new(-9.0, 0.0), Mouse::Released, t), [Act::Set { key: "slide", to: 1 }]);
    }

    #[test]
    fn a_control_gets_the_next_key() {
        let (mut m, t) = (menu(), Instant::now());
        m.act(Do::LeafAfter, t);
        assert_eq!(m.act(Do::Right, t), [], "only Enter begins that");
        assert_eq!(m.act(Do::Enter, t), [Act::Listen(true)]);
        assert!(m.listens() && m.view().status.is_some());
        assert_eq!(m.heard(b'E'), [Act::Listen(false), Act::Bind { key: "Jump", to: Some(b'E') }]);
        assert!(!m.listens());
        m.act(Do::Enter, t);
        assert_eq!(m.heard(DELETE), [Act::Listen(false), Act::Bind { key: "Jump", to: None }]);
        m.act(Do::Enter, t);
        assert_eq!(m.heard(ESCAPE), [Act::Listen(false)]);
        m.act(Do::Down, t);
        assert_eq!(m.act(Do::Enter, t), [Act::Told("back")]);
        // What the environment says stays.
        m.act(Do::Down, t);
        assert_eq!(m.act(Do::Right, t), []);
        assert!(m.changed.is_none() && m.view().status.is_some_and(|s| s.problem && s.text.contains("LARP_SET")));
        m.act(Do::Up, t);
        assert_eq!(m.act(Do::Left, t), []);
        m.act(Do::LeafAfter, t);
        assert_eq!(m.item().unwrap().key, "a");
    }

    #[test]
    fn how_it_went_is_said_until_the_next_key() {
        let (mut m, t) = (menu(), Instant::now());
        m.went("a", Err("the disk is full".into()));
        assert_eq!(m.view().status, Some(Status { text: "a: the disk is full".into(), problem: true }));
        m.act(Do::Down, t);
        assert_eq!(m.view().status, None);
        m.went("a", Ok(()));
        assert_eq!(m.view().status, Some(Status { text: "a: a1".into(), problem: false }));
        assert!(m.runs(Runs { fps: Some(40.0), ..Runs::default() }) && !m.runs(Runs { fps: Some(40.0), ..Runs::default() }));
    }
}
