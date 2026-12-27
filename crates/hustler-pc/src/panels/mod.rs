//! Panels of ours over the picture (`docs/PC_RENDER.md`, "Panels"): how the game runs (F9) and the player's settings (F10).
//!
//! A thread of its own has them. It hears the keys from the window, reads the pads while the menu is open, does what the player wants, and paints a
//! panel anew when something on it has changed. The renderer asks with every picture what lies over it: a look at one number as long as nothing does.
mod catalog;
pub(crate) mod controls;
mod figures;
mod load;
mod menu;
mod page;
mod paint;
pub(crate) mod waiting;
mod working;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use hustler_input::{mnk, pad};
use larp_game::settings::{Setting, Target};
use larp_overlay::settings::{SIZE, SettingsView};
use larp_overlay::hud::Much;
use larp_overlay::{Limiter, Picture, Point, Theme, Vram};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK_EX, MapVirtualKeyW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, HTCLIENT, IDC_ARROW, LoadCursorW, SetCursor, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SETCURSOR, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::{render, settings};
use figures::{Figures, Found};
use load::Load;
use catalog::Kind;
use menu::{Act, Do, Head, Is, Item, Leaf, Menu, Mouse, One, Runs};
use page::Page;

/// A panel as it lies over a picture.
pub(crate) struct Pane {
    /// Its upper left corner in the picture.
    pub(crate) at: [u32; 2],
    pub(crate) size: [u32; 2],
    /// Row by row: blue in the lowest byte, green, red, and how much it covers. The colours are multiplied by that.
    pub(crate) texels: Vec<u32>,
}

/// The menu is open.
static OPEN: AtomicBool = AtomicBool::new(false);
/// How much panels cover of the picture (percent), and how large the menu is.
static OPACITY: AtomicU32 = AtomicU32::new(100);
static MENU: AtomicU32 = AtomicU32::new(100);
/// How much of the picture is seen through the figures, in percent.
static CLEAR: AtomicU32 = AtomicU32::new(90);
/// The panels are dark.
static NIGHT: AtomicBool = AtomicBool::new(false);
/// How much there is of the figures: none, one line, how fast the game runs, all.
static FIGURES: AtomicU8 = AtomicU8::new(1);
/// The keys of the menu, of the figures and of first person (0: none).
static KEYS: [AtomicU8; 3] = [AtomicU8::new(0x79), AtomicU8::new(0x78), AtomicU8::new(0x76)];
/// What holds the game up is said: 0 never, 1 while something does, 2 always.
static ALERTS: AtomicU8 = AtomicU8::new(0);
/// The size of the pictures the panels lie over: width, height.
static PICTURE: AtomicU64 = AtomicU64::new(0);
/// Something lies over them.
static ANY: AtomicBool = AtomicBool::new(false);
static PANES: Mutex<Vec<Arc<Pane>>> = Mutex::new(Vec::new());
static THREAD: OnceLock<Sender<Event>> = OnceLock::new();
/// The menu waits for a key or a button of the mouse.
static LISTENS: AtomicBool = AtomicBool::new(false);
/// Where the mouse is in the picture (two decimals, x in the upper half), and whether the thread has yet to look at that.
static MOUSE: AtomicU64 = AtomicU64::new(0);
static MOVED: AtomicBool = AtomicBool::new(false);
/// What was changed and waits for the next start.
static WAITS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
/// ... which the menu calls so.
const NEXT_START: &str = "Next start";

fn waits(key: &str) -> bool {
    lock(&WAITS).iter().any(|k| *k == key)
}

/// What the thread hears of.
enum Event {
    /// The menu was opened or closed, there are more or fewer figures, or the picture has another size.
    Changed,
    /// A key went down while the menu is open; again and again as long as it is held.
    Key { vk: u8, again: bool },
    /// The mouse does something over the menu (where: [`MOUSE`]).
    Mouse(Mouse),
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn tell(event: Event) {
    if let Some(thread) = THREAD.get() {
        let _ = thread.send(event);
    }
}

/// Begins the thread that has the panels. Without it there are none, and the game runs as well.
pub fn install() {
    let (say, heard) = channel();
    match std::thread::Builder::new().name("pc-panels".into()).spawn(move || Panels::default().run(&heard)) {
        Ok(_) => _ = THREAD.set(say),
        Err(e) => tracing::warn!("panels: there are none: {e}"),
    }
    if FIGURES.load(Relaxed) > 0 || ALERTS.load(Relaxed) > 0 {
        tell(Event::Changed);
    }
}

/// What F10 calls an option, for the pause menu's screen.
pub(crate) fn option_name(of: &'static larp_game::settings::Setting) -> &'static str {
    catalog::label(of)
}

/// What F10 calls one of its values.
pub(crate) fn choice_name(of: &'static larp_game::settings::Setting, value: &str) -> String {
    let known = of.choices.iter().find(|c| c.text == value);
    known.map_or_else(|| value.into(), |c| catalog::choice(of.key, c.text).into_owned())
}

/// What the settings say: how much of the figures there is, how much panels cover, and how large the menu is.
pub(crate) fn figures(much: Option<f64>) {
    FIGURES.store(much.unwrap_or(1.0).clamp(0.0, 3.0) as u8, Relaxed);
    tell(Event::Changed);
}

/// The player chooses the key of the menu (0), of the figures (1) or of first person (2); `None`: the usual one.
pub(crate) fn key(which: usize, vk: Option<u8>) {
    KEYS[which].store(vk.unwrap_or([0x79, 0x78, 0x76][which]), Relaxed);
    hustler_input::program_keys([0, 1, 2].map(|i| KEYS[i].load(Relaxed)));
}

pub(crate) fn key_of(which: usize) -> usize {
    KEYS[which].load(Relaxed).into()
}

pub(crate) fn alerts(when: u8) {
    ALERTS.store(when, Relaxed);
    tell(Event::Changed);
}

pub(crate) fn opacity(percent: Option<f64>) {
    OPACITY.store(percent.unwrap_or(100.0).clamp(20.0, 100.0) as u32, Relaxed);
    tell(Event::Changed);
}

pub(crate) fn transparency(percent: Option<f64>) {
    CLEAR.store(percent.unwrap_or(90.0).clamp(0.0, 100.0) as u32, Relaxed);
    tell(Event::Changed);
}

pub(crate) fn at_night(dark: bool) {
    NIGHT.store(dark, Relaxed);
    tell(Event::Changed);
}

fn theme() -> Theme {
    if NIGHT.load(Relaxed) { Theme::FLAMINGO_NIGHT } else { Theme::FLAMINGO }
}

pub(crate) fn menu_size(percent: Option<f64>) {
    MENU.store(percent.unwrap_or(100.0).clamp(50.0, 150.0) as u32, Relaxed);
    tell(Event::Changed);
}

/// The menu is open: pads, keys and the mouse are its own.
pub fn open() -> bool {
    OPEN.load(Relaxed)
}

/// What lies over a picture of this size.
pub(crate) fn over(size: [u32; 2]) -> Vec<Arc<Pane>> {
    let picture = u64::from(size[0]) << 32 | u64::from(size[1]);
    if PICTURE.load(Relaxed) != picture {
        PICTURE.store(picture, Relaxed);
        tell(Event::Changed);
    }
    if ANY.load(Acquire) { lock(&PANES).clone() } else { Vec::new() }
}

/// Whom a message for the game's window is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum For {
    /// The game and Windows.
    Windows,
    /// It belongs to a panel, and nothing comes of it.
    Nobody,
    /// More or fewer figures.
    Figures,
    /// The menu opens or closes.
    Opening,
    /// A key that went down for the menu.
    Menu,
}

/// ... with the menu `open` or not.
fn meant(message: u32, wparam: usize, lparam: isize, open: bool) -> For {
    const ALT: isize = 1 << 29;
    const F4: usize = 0x73;
    let [menu, figures] = [0, 1].map(|which| key_of(which) == wparam && wparam != 0);
    match (wparam, message) {
        // (Windows closes the window for it, and that ends the game, whoever has F4.)
        (F4, WM_SYSKEYDOWN) if lparam & ALT != 0 => For::Windows,
        (_, WM_KEYUP | WM_SYSKEYUP) if menu || figures => For::Nobody,
        (_, WM_KEYDOWN | WM_SYSKEYDOWN) if menu => For::Opening,
        (_, WM_KEYDOWN | WM_SYSKEYDOWN) if figures => For::Figures,
        (_, WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR) if open => For::Nobody,
        (_, WM_KEYDOWN | WM_SYSKEYDOWN) if open => For::Menu,
        _ => For::Windows,
    }
}

/// A message for the game's window. True: it was for a panel, and Windows has nothing more to do with it.
pub(crate) fn message(window: HWND, message: u32, wparam: usize, lparam: isize) -> bool {
    const STILL_DOWN: isize = 1 << 30;
    if THREAD.get().is_none() {
        return false;
    }
    if open() && !LISTENS.load(Relaxed) && let Some(taken) = mouse(window, message, wparam, lparam) {
        return taken;
    }
    let again = lparam & STILL_DOWN != 0;
    match meant(message, wparam, lparam, open()) {
        For::Windows => return false,
        For::Figures if !again => {
            FIGURES.store((FIGURES.load(Relaxed) + 1) % 4, Relaxed);
            tell(Event::Changed);
        }
        For::Opening if !again => {
            OPEN.fetch_xor(true, Relaxed);
            tell(Event::Changed);
        }
        For::Menu => tell(Event::Key { vk: which(wparam, lparam), again }),
        For::Nobody | For::Figures | For::Opening => {}
    }
    true
}

/// The mouse while the menu is open: whether that is all that comes of the message; `None`: it is not the mouse's.
fn mouse(window: HWND, message: u32, wparam: usize, lparam: isize) -> Option<bool> {
    let place = || {
        let at = [lparam as u16 as i16, (lparam >> 16) as u16 as i16];
        let mut inside = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: a plain question about the window the message is for.
        let known = unsafe { GetClientRect(window, &mut inside) } != 0 && inside.right > 0 && inside.bottom > 0;
        let picture = PICTURE.load(Relaxed);
        if known {
            // (The picture fills the window, whatever its size.)
            let part = |at: i16, picture: u32, window: i32| (f32::from(at) * picture as f32 / window as f32).to_bits();
            let [x, y] = [part(at[0], (picture >> 32) as u32, inside.right), part(at[1], picture as u32, inside.bottom)];
            MOUSE.store(u64::from(x) << 32 | u64::from(y), Relaxed);
        }
    };
    match message {
        WM_MOUSEMOVE => {
            place();
            // (There are more of them than pictures of the menu.)
            if !MOVED.swap(true, AcqRel) {
                tell(Event::Mouse(Mouse::Moved));
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            place();
            tell(Event::Mouse(Mouse::Pressed));
        }
        // (What went down before the menu was there comes up for the game.)
        WM_LBUTTONUP => {
            place();
            tell(Event::Mouse(Mouse::Released));
            return Some(false);
        }
        WM_MOUSEWHEEL => {
            let turned = i32::from((wparam >> 16) as u16 as i16);
            tell(Event::Mouse(Mouse::Wheel(if turned > 0 { -1 } else { 1 })));
        }
        WM_SETCURSOR if lparam as u16 as u32 == HTCLIENT => {
            // SAFETY: Windows' own arrow, on the window's thread.
            unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_ARROW)) };
        }
        _ => return None,
    }
    Some(true)
}

/// The key that went down: of those there are two of, which one.
fn which(wparam: usize, lparam: isize) -> u8 {
    const EXTENDED: isize = 1 << 24;
    const SHIFT: usize = 0x10;
    const CONTROL: usize = 0x11;
    const ALT: usize = 0x12;
    let right = lparam & EXTENDED != 0;
    match wparam {
        // SAFETY: a plain question.
        SHIFT => match unsafe { MapVirtualKeyW((lparam >> 16 & 0xff) as u32, MAPVK_VSC_TO_VK_EX) } {
            0xa1 => 0xa1,
            _ => 0xa0,
        },
        CONTROL => 0xa2 + u8::from(right),
        ALT => 0xa4 + u8::from(right),
        other => other as u8,
    }
}

/// What a key wants of the menu. (Held down, only the ones that go somewhere do it again.)
fn wanted(vk: u8, again: bool) -> Option<Do> {
    let what = match vk {
        0x26 => Do::Up,
        0x28 => Do::Down,
        0x25 => Do::Left,
        0x27 => Do::Right,
        0x0d => Do::Enter,
        0x1b => Do::Back,
        0x2e | 0x08 => Do::Usual,
        0x21 => Do::LeafBefore,
        0x22 | 0x09 => Do::LeafAfter,
        _ => return None,
    };
    (!again || matches!(what, Do::Up | Do::Down | Do::Left | Do::Right)).then_some(what)
}

/// The pads as the menu uses them: what goes down counts, and a direction that is held counts again and again.
#[derive(Default)]
struct Pads {
    held: Option<u32>,
    again: Option<(u32, Instant)>,
}

impl Pads {
    const DIRECTIONS: u32 = pad::UP | pad::DOWN | pad::LEFT | pad::RIGHT;
    const FIRST: Duration = Duration::from_millis(350);
    const EVERY: Duration = Duration::from_millis(90);

    /// The buttons that are pressed; the left stick is the four of the cross as well.
    fn buttons(now: &pad::PadState) -> u32 {
        let far = |v: f32, less: u32, more: u32| match v {
            ..=-0.6 => less,
            0.6.. => more,
            _ => 0,
        };
        now.buttons | far(now.left_y, pad::DOWN, pad::UP) | far(now.left_x, pad::LEFT, pad::RIGHT)
    }

    fn read(&mut self, buttons: u32, now: Instant) -> Option<Do> {
        // (What is held while the menu opens was meant for the game.)
        let before = self.held.replace(buttons).unwrap_or(buttons);
        let new = buttons & !before;
        let mut what = new;
        if new & Self::DIRECTIONS != 0 {
            self.again = Some((new & Self::DIRECTIONS, now + Self::FIRST));
        } else if let Some((which, at)) = self.again {
            if buttons & which == 0 {
                self.again = None;
            } else if now >= at {
                self.again = Some((which, now + Self::EVERY));
                what |= which;
            }
        }
        let all = [
            (pad::UP, Do::Up),
            (pad::DOWN, Do::Down),
            (pad::LEFT, Do::Left),
            (pad::RIGHT, Do::Right),
            (pad::A, Do::Enter),
            (pad::B, Do::Back),
            (pad::X, Do::Usual),
            (pad::LEFT_SHOULDER, Do::LeafBefore),
            (pad::RIGHT_SHOULDER, Do::LeafAfter),
        ];
        all.iter().find(|(button, _)| what & button != 0).map(|&(_, what)| what)
    }
}

/// All settings as the menu shows them.
fn leaves() -> Vec<Leaf> {
    let all = settings::shown();
    let value = |key: &str| all.iter().find(|o| o.def.key == key).map_or(0.0, now);
    // (Only what does something as the others are.)
    let options = all.iter().filter(|o| catalog::relevant(o.def.key, &value)).map(|o| (false, item(o)));
    sorted(options.chain(controls::items().into_iter().map(|i| (true, i))).collect())
}

/// Puts them on their pages, each under its heading; the first word of each: whether it is a control.
fn sorted(mut all: Vec<(bool, Item)>) -> Vec<Leaf> {
    let mut leaves = Vec::new();
    for (name, groups) in &catalog::PAGES {
        let mut leaf = Leaf { name, heads: Vec::new(), items: Vec::new() };
        for group in *groups {
            let before = leaf.items.len();
            let there = group.keys.iter().filter_map(|key| all.iter().position(|(_, i)| i.key == *key).map(|at| all.remove(at).1)).collect::<Vec<_>>();
            if !there.is_empty() || group.major {
                leaf.heads.push(Head { before, title: group.title, note: group.note, major: group.major });
            }
            leaf.items.extend(there);
        }
        leaves.push(leaf);
    }
    for (control, item) in all {
        let (page, title) = catalog::rest(item.key, control);
        let leaf: &mut Leaf = &mut leaves[page];
        if leaf.heads.last().is_none_or(|h| h.title != title) {
            leaf.heads.push(Head { before: leaf.items.len(), title, note: None, major: false });
        }
        leaf.items.push(item);
    }
    leaves
}

/// The value an option has.
fn now(o: &settings::Shown) -> f64 {
    let text = o.fixed.as_ref().map_or(o.usual.as_str(), |f| f.0.as_str());
    let named = || o.def.choices.iter().find(|c| c.text == text);
    let choice = if o.fixed.is_some() { named() } else { o.pick.map(|pick| &o.def.choices[pick]).or_else(named) };
    choice.map_or(0.0, |c| c.value)
}

/// What the menu calls a value: by the name the file has for it, and the one players know if that is another.
fn called(of: &Setting, value: &str) -> String {
    let known = of.choices.iter().find(|c| c.text == value);
    known.map_or_else(|| value.into(), |c| catalog::choice(of.key, c.text).into_owned())
}

/// What the menu says of an option. (The table is the earlier program's, too, and tells of its upscalers.)
fn about(of: &Setting) -> &'static str {
    match of.target {
        Target::UpscalerScale => "How much of the picture is drawn before DLSS or FSR makes it whole: less is faster, native is all of it (DLAA). The game's own upscaler does not go by it.",
        Target::RayReconstruction => "With FSR on a Radeon RX 9000: FSR Ray Regeneration cleans the reflections the game traces. With DLSS: NVIDIA's model takes the noise out of reflections, shadows and light while it makes the picture large, in the place of DLSS. It works only while DLSS is the upscaler and needs nvngx_dlssd.dll. It has to be on when the game starts: PLAY.cmd asks for it every time.",
        _ => of.about,
    }
}

fn item(o: &settings::Shown) -> Item {
    use larp_game::settings::When;
    let is = match &o.fixed {
        Some((value, by)) => Is::Fixed { value: called(o.def, value), by },
        None => {
            let order = catalog::order(o.def);
            let mut of: Vec<_> = order.iter().map(|&i| called(o.def, o.def.choices[i].text)).collect();
            // (Called by one more than its number: nought is nobody's choice.)
            let mut to: Vec<_> = order.iter().map(|i| i + 1).collect();
            let mut usual = order.iter().position(|&i| o.def.choices[i].text == o.usual);
            let mut kind = catalog::kind(o.def);
            if usual.is_none() {
                // None of the choices is what it is by itself.
                of.insert(0, if o.usual.is_empty() { "Game".into() } else { o.usual.clone() });
                to.insert(0, 0);
                usual = Some(0);
                if kind == Kind::Switch {
                    kind = Kind::Stepper;
                }
            }
            let at = o.pick.and_then(|pick| to.iter().position(|&t| t == pick + 1)).or(usual).unwrap_or(0);
            Is::One(One { of, to, at, usual, chosen: o.pick.is_some(), back: 0, kind })
        }
    };
    let when = match o.def.when {
        When::Now => "Now",
        When::Reset => "Now, the picture resets once",
        When::Start(_) => NEXT_START,
    };
    let key = o.def.key;
    Item { key, label: catalog::label(o.def), about: about(o.def).into(), notice: catalog::notice(key), when, waits: waits(key), is }
}

/// What the thread has.
#[derive(Default)]
struct Panels {
    menu: Option<Menu>,
    pads: Pads,
    /// The menu as it was painted last, and how many texels there are to one of its units; and the one the mouse holds something on.
    view: Option<SettingsView>,
    scale: f32,
    held: Option<([f32; 2], f32)>,
    /// How the game runs, for the menu's head: what is counted, and when it is looked at again.
    runs: Option<(Load, Instant)>,
    /// Whether what the player is at works.
    works: working::Look,
    /// The figures: how much of them is painted, and when they are painted anew.
    figures: u8,
    load: Option<Load>,
    next: Option<Instant>,
    /// The panels as they were painted last: the menu, the figures, what holds the game up.
    painted: [Option<Arc<Pane>>; 3],
    /// What holds the game up: when it is looked for again, what the last look found, and what stands there.
    look: Option<Instant>,
    found: Option<Found>,
    said: Option<String>,
    /// The size of the picture they were painted for.
    picture: [u32; 2],
    failed: bool,
}

impl Panels {
    /// How often the pads are read while the menu is open.
    const PADS: Duration = Duration::from_millis(12);
    /// How often it looks for what holds the game up.
    const LOOKS: Duration = Duration::from_secs(1);
    /// How often the menu says how the game runs.
    const RUNS: Duration = Duration::from_millis(500);
    /// How often there are new figures.
    const FIGURES: Duration = Duration::from_millis(250);

    fn run(mut self, heard: &Receiver<Event>) {
        loop {
            let event = if self.menu.is_some() {
                heard.recv_timeout(Self::PADS)
            } else if let Some(next) = self.next.into_iter().chain(self.look).min() {
                heard.recv_timeout(next.saturating_duration_since(Instant::now()))
            } else {
                heard.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            let event = match event {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            self.turn(event, Instant::now());
        }
    }

    fn turn(&mut self, event: Option<Event>, now: Instant) {
        let packed = PICTURE.load(Relaxed);
        let picture = [(packed >> 32) as u32, packed as u32];
        let another = std::mem::replace(&mut self.picture, picture) != picture;
        let figures = FIGURES.load(Relaxed);
        let mut menu_changed = another;
        if open() && self.menu.is_none() {
            let mut menu = Menu::new(leaves(), mnk::vk_name(KEYS[0].load(Relaxed)));
            if let Some(first) = settings::trouble().or_else(|| mnk::trouble().into_iter().next()) {
                menu.tells(first);
            }
            self.menu = Some(menu);
            self.pads = Pads::default();
            menu_changed = true;
        }
        let placed = self.held.or_else(|| self.painted[0].as_ref().map(|p| (p.at.map(|n| n as f32), self.scale)));
        if let Some(menu) = &mut self.menu {
            let mut acts = Vec::new();
            if !open() {
                // (The key that closes it ends what was begun.)
                acts.extend(menu.settle());
                acts.push(Act::Close);
            }
            match event {
                Some(Event::Key { vk, again }) if menu.listens() => {
                    if !again {
                        acts.extend(menu.heard(vk));
                    }
                }
                Some(Event::Key { vk, again }) => {
                    if let Some(what) = wanted(vk, again) {
                        acts.extend(menu.act(what, now));
                        menu_changed = true;
                    }
                }
                Some(Event::Mouse(what)) => {
                    if what == Mouse::Moved {
                        MOVED.store(false, Release);
                    }
                    if let Some((from, scale)) = placed.filter(|_| !menu.listens()) {
                        let at = MOUSE.load(Relaxed);
                        let [x, y] = [(at >> 32) as u32, at as u32].map(f32::from_bits);
                        acts.extend(menu.mouse(Point::new((x - from[0]) / scale, (y - from[1]) / scale), what, now));
                        // (The menu's own size can be what the mouse holds: its place counts as it was.)
                        self.held = placed.filter(|_| menu.holds());
                        menu_changed = true;
                    }
                }
                _ => {}
            }
            if menu.listens() {
                acts.extend(mnk::take_rebind_mouse_vk().map(|vk| menu.heard(vk)).unwrap_or_default());
            }
            if let Some(what) = self.pads.read(Pads::buttons(&hustler_input::pads_now()), now) {
                // (No button of a pad can be a key.)
                let what = if menu.listens() { menu.heard(0x1b) } else { menu.act(what, now) };
                acts.extend(what);
                menu_changed = true;
            }
            acts.extend(menu.due(now));
            menu_changed |= !acts.is_empty();
            let (load, next) = self.runs.get_or_insert_with(|| (Load::default(), now));
            let looks = now >= *next;
            if looks {
                *next = now + Self::RUNS;
                menu_changed |= menu.runs(runs(load, now));
            }
            if looks || menu_changed {
                let says = menu.at().and_then(|(key, on)| {
                    let says = working::of(key, on).or_else(|| working::of_what_is_left_out(key, on));
                    self.works.at(key, says, now)
                });
                menu_changed |= menu.works(says);
            }
            let closes = acts.contains(&Act::Close);
            for act in acts {
                done(menu, act);
            }
            LISTENS.store(menu.listens(), Relaxed);
            if closes {
                mnk::set_capturing_rebind(false);
                OPEN.store(false, Relaxed);
                LISTENS.store(false, Relaxed);
                (self.menu, self.view, self.held, self.runs) = (None, None, None, None);
            }
        }
        let figures_due = figures > 0 && (another || figures != self.figures || self.next.is_none_or(|next| now >= next));
        let alerts = ALERTS.load(Relaxed);
        let mut alert_changed = false;
        if alerts == 0 {
            self.look = None;
            alert_changed = self.said.take().is_some();
        } else if self.look.is_none_or(|look| now >= look) {
            self.look = Some(now + Self::LOOKS);
            alert_changed = self.looks(alerts, now);
        }
        if !menu_changed && !figures_due && !alert_changed && figures == self.figures {
            return;
        }
        self.figures = figures;
        if picture[0] == 0 {
            return;
        }
        if menu_changed {
            let view = self.menu.as_mut().map(Menu::view);
            let scale = menu_scale(picture, MENU.load(Relaxed));
            // (The mouse moves a lot over what does not change.)
            if view.is_none() || view != self.view || scale != self.scale || self.painted[0].is_none() || another || opacity_changed() {
                self.painted[0] = view.as_ref().map(|view| Arc::new(drawn(view, picture, scale)));
                (self.view, self.scale) = (view, scale);
            }
        }
        if figures == 0 {
            (self.painted[1], self.next) = (None, None);
            if alerts == 0 {
                self.load = None;
            }
        } else if figures_due {
            self.next = Some(now + Self::FIGURES);
            let much = match figures {
                1 => Much::Line,
                2 => Much::Few,
                _ => Much::All,
            };
            let load = self.load.get_or_insert_with(Load::default);
            let mut numbers = Figures::of_frames(&render::frames::last_minute());
            numbers.shown = render::streamline::shown_for_one().or_else(render::fsrfg::shown_for_one);
            if much != Much::Line {
                load.fill(&mut numbers, now);
            }
            self.painted[1] = Some(Arc::new(figure(&numbers.hud(much), picture, settings::panel_scale(), settings::panel_place())));
        }
        if alert_changed || another {
            let page = self.said.as_deref().map(figures::said);
            self.painted[2] = page.and_then(|page| self.paint(&page, settings::panel_scale(), Place([1, 0], true)));
        }
        let panes: Vec<_> = self.painted.iter().rev().flatten().cloned().collect();
        let any = !panes.is_empty();
        *lock(&PANES) = panes;
        ANY.store(any, Release);
    }

    /// Looks for what holds the game up; whether there is something else to say than before.
    fn looks(&mut self, alerts: u8, now: Instant) -> bool {
        let mut numbers = Figures::default();
        if render::frames::world_drawn() {
            self.load.get_or_insert_with(Load::default).fill(&mut numbers, now);
        }
        let found = numbers.holds_up(alerts == 2);
        // (Twice in a row: what is over by the next look nobody could have read.)
        let same = found.as_ref().map(|f| f.0) == self.found.as_ref().map(|f| f.0);
        let says = if same { found.as_ref().map(|f| f.1.clone()) } else { None };
        self.found = found;
        let changed = says != self.said;
        self.said = says;
        changed
    }

    /// A panel for the picture as it is; `scale`: of the usual size of its text.
    fn paint(&mut self, page: &Page, scale: f32, place: Place) -> Option<Arc<Pane>> {
        let [width, height] = self.picture.map(|n| n as f32);
        // Text is a little over a sixtieth of the picture high, and smaller where the panel would not fit.
        let em = (height / 64.0 * scale).min(0.94 * width / page.size[0]).min(0.94 * height / page.size[1]).max(6.0);
        match paint::paint(page, em) {
            Ok((size, texels)) => {
                let free = [0, 1].map(|i| self.picture[i].saturating_sub(size[i]));
                let Place(of, edge) = place;
                let margin = if edge { 0 } else { em.round() as u32 };
                let at = [0, 1].map(|i| match of[i] {
                    0 => margin.min(free[i]),
                    1 => free[i] / 2,
                    _ => free[i].saturating_sub(margin),
                });
                Some(Arc::new(Pane { at, size, texels }))
            }
            Err(why) => {
                if !std::mem::replace(&mut self.failed, true) {
                    tracing::warn!("panels: {why}");
                }
                None
            }
        }
    }
}

/// Texels for one unit of the menu: a part of the picture's height, and all of it where it would not fit.
fn menu_scale(picture: [u32; 2], percent: u32) -> f32 {
    let [width, height] = picture.map(|n| n as f32);
    (height / 720.0 * percent as f32 / 100.0).min(0.98 * width / SIZE.width).min(0.98 * height / SIZE.height).max(0.1)
}

/// Whether panels cover more or less than when this was last asked, or have other colours.
fn opacity_changed() -> bool {
    static BEFORE: AtomicU32 = AtomicU32::new(0);
    let now = OPACITY.load(Relaxed) * 2 + u32::from(NIGHT.load(Relaxed));
    BEFORE.swap(now, Relaxed) != now
}

/// What the overlay's drawing gives, as the picture takes it.
fn pane(drawn: &Picture, at: [u32; 2]) -> Pane {
    let texel = |([r, g, b], a): (&[u8; 3], &u8)| u32::from_le_bytes([*b, *g, *r, *a]);
    Pane { at, size: [drawn.width, drawn.height], texels: drawn.pixels.iter().zip(&drawn.alpha).map(texel).collect() }
}

/// The figures in their corner. (`of`: across and down, 0 at the beginning, 1 in the middle, 2 at the end.)
fn figure(hud: &larp_overlay::Hud, picture: [u32; 2], scale: f32, of: [u8; 2]) -> Pane {
    let [width, height] = picture.map(|n| n as f32);
    let size = hud.size();
    // (Text as high as the panels had it before: a little over a sixtieth of the picture.)
    let scale = (height / 64.0 / 15.0 * scale).min(0.94 * width / size.width).min(0.94 * height / size.height).max(0.3);
    let drawn = hud.draw(&theme(), scale, CLEAR.load(Relaxed));
    let margin = (10.0 * scale).round() as u32;
    let free = [picture[0].saturating_sub(drawn.width), picture[1].saturating_sub(drawn.height)];
    let at = [0, 1].map(|i| match of[i] {
        0 => margin.min(free[i]),
        1 => free[i] / 2,
        _ => free[i].saturating_sub(margin),
    });
    pane(&drawn, at)
}

/// The menu in the middle of a picture.
fn drawn(view: &SettingsView, picture: [u32; 2], scale: f32) -> Pane {
    let theme = theme();
    let opacity = OPACITY.load(Relaxed);
    let drawn = view.draw_with_opacity(&theme.for_opacity(opacity), scale, opacity);
    pane(&drawn, [picture[0].saturating_sub(drawn.width) / 2, picture[1].saturating_sub(drawn.height) / 2])
}

/// How the game runs, for the head of the menu.
fn runs(load: &mut Load, now: Instant) -> Runs {
    let mut numbers = Figures::of_frames(&render::frames::last_minute());
    load.fill(&mut numbers, now);
    let limiter = numbers.holds_up(true).map(|(kind, headline)| {
        let figure = numbers.card.filter(|_| kind >= 3).map(|busy| format!("The graphics card is {busy:.0}% busy"));
        Limiter { headline, figure, tip: None, urgent: kind < 3 }
    });
    let fps = numbers.frame.filter(|&ms| ms > 0.0).map(|ms| (1000.0 / ms * render::streamline::shown_for_one().or_else(render::fsrfg::shown_for_one).unwrap_or(1.0)).round());
    let vram = numbers.card_memory.map(|[used, budget]| Vram { used, target: None, budget, pools: Vec::new() });
    Runs { limiter, fps, vram }
}

/// Across and down: at the beginning (0), in the middle (1), at the end (2); and whether it lies at the very edge.
#[derive(Clone, Copy)]
struct Place([u8; 2], bool);

/// Does what the player wanted, and lets the menu say how it went.
fn done(menu: &mut Menu, act: Act) {
    let (key, went) = match act {
        Act::Close => return,
        Act::Listen(on) => return mnk::set_capturing_rebind(on),
        Act::Set { key, to } if controls::has(key) => (key, controls::set(key, to)),
        Act::Set { key, to } => (key, settings::choose(key, to.checked_sub(1))),
        Act::Bind { key, to } => (key, controls::bind(key, to)),
        Act::Told(key) => (key, controls::told(key)),
    };
    if let Err(why) = &went {
        tracing::warn!("panels: {key}: {why}");
    }
    menu.renew(leaves());
    if went.is_ok() && menu.waits(key) {
        lock(&WAITS).push(key);
        menu.renew(leaves());
    }
    menu.went(key, went);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_says_dlaa_and_the_file_native() {
        let of = |key: &str| larp_game::settings::SETTINGS.iter().find(|s| s.key == key).expect("an option");
        let mode = settings::Shown { def: of("upscaler_mode"), usual: "performance".into(), pick: Some(0), fixed: None };
        let shown = item(&mode);
        let Is::One(one) = &shown.is else { panic!("it can be chosen") };
        assert_eq!((one.of[one.at].as_str(), one.of[one.usual.unwrap()].as_str(), one.of[0].as_str()), ("Native (DLAA)", "Performance", "Ultra performance"));
        assert_eq!((one.to[one.at], one.back, one.chosen), (1, 0, true));
        assert_eq!(settings::named("upscaler_mode", "native"), Ok(Some(0)));
        assert!(shown.about.contains("DLAA") && !shown.about.contains("Series S"));
        // An environment variable that says it is called the same; every other option keeps its words.
        let fixed = item(&settings::Shown { fixed: Some(("native".into(), "LARP_UPSCALER_SCALE")), pick: None, usual: String::new(), ..mode });
        assert!(matches!(&fixed.is, Is::Fixed { value, .. } if value == "Native (DLAA)"));
        assert_eq!((called(of("upscaler"), "dlss"), about(of("upscaler"))), ("DLSS".to_owned(), of("upscaler").about));
    }

    /// (HUSTLER_MENU_PICTURES: a folder for the pages as raw RGBA, for a person to look at.)
    #[test]
    fn every_page_is_drawn_and_every_option_has_its_place() {
        let shown = |def: &'static Setting| settings::Shown { def, usual: def.choices[0].text.into(), pick: (def.choices.len() > 2).then_some(1), fixed: None };
        let all: Vec<_> = larp_game::settings::SETTINGS.iter().filter(|s| !(s.at_launch() || s.ini_only())).map(|s| (false, item(&shown(s)))).collect();
        let n = all.len();
        let leaves = sorted(all);
        assert_eq!(leaves.iter().map(|l| l.items.len()).sum::<usize>(), n);
        assert!(leaves.iter().flat_map(|l| &l.heads).all(|h| !h.title.starts_with("Other")), "each has a place of its own");
        let mut menu = Menu::new(leaves, "F10".into());
        menu.runs(Runs {
            limiter: Some(Limiter { headline: "The graphics card sets the pace".into(), figure: Some("The graphics card is 97% busy".into()), tip: None, urgent: false }),
            fps: Some(41.0),
            vram: Some(Vram { used: 9 << 30, target: None, budget: 15 << 30, pools: Vec::new() }),
        });
        let picture = [1920, 1080];
        if let Ok(folder) = std::env::var("HUSTLER_MENU_PICTURES") {
            NIGHT.store(std::env::var_os("HUSTLER_MENU_NIGHT").is_some(), Relaxed);
            std::fs::create_dir_all(folder).unwrap();
        }
        for page in 0..catalog::PAGES.len() {
            if page == 0 {
                (0..13).for_each(|_| _ = menu.act(Do::Down, Instant::now()));
            }
            let pane = drawn(&menu.view(), picture, menu_scale(picture, 100));
            assert_eq!((pane.size, pane.at), ([1680, 1020], [120, 30]));
            assert_eq!((pane.texels[0], pane.texels[1680 * 400 + 700] >> 24), (0, 255), "round corners, and it covers what is behind");
            if let Ok(folder) = std::env::var("HUSTLER_MENU_PICTURES") {
                let bytes: Vec<u8> = pane.texels.iter().flat_map(|t| { let [b, g, r, _] = t.to_le_bytes(); [r, g, b, 255] }).collect();
                std::fs::write(format!("{folder}/{page}.rgba"), bytes).unwrap();
            }
            menu.act(Do::LeafAfter, Instant::now());
        }
        assert_eq!(menu_scale([800, 1080], 150), 0.98 * 800.0 / SIZE.width);
    }

    #[test]
    fn keys_go_to_the_menu_only_while_it_is_open() {
        assert_eq!((wanted(0x26, true), wanted(0x0d, false), wanted(0x0d, true), wanted(b'W', false)), (Some(Do::Up), Some(Do::Enter), None, None));
        const RIGHT: isize = 1 << 24;
        assert_eq!([which(0x11, 0), which(0x11, RIGHT), which(0x12, RIGHT), which(b'Q'.into(), RIGHT)], [0xa2, 0xa3, 0xa5, b'Q']);
        // (The left and the right one have places of their own on every keyboard.)
        assert_eq!([which(0x10, 0x2a << 16), which(0x10, 0x36 << 16)], [0xa0, 0xa1]);
        // Alt+F4 ends the game with the menu open too; F4 alone, and Alt with another key, are the menu's.
        const ALT: isize = 1 << 29;
        let to = |message, wparam, lparam| meant(message, wparam, lparam, true);
        assert_eq!(to(WM_SYSKEYDOWN, 0x73, ALT), For::Windows);
        assert_eq!(to(WM_SYSKEYDOWN, 0x73, ALT | 1 << 30), For::Windows);
        assert_eq!(to(WM_KEYDOWN, 0x73, 0), For::Menu);
        assert_eq!(to(WM_SYSKEYDOWN, b'Q'.into(), ALT), For::Menu);
        assert_eq!((to(WM_SYSCHAR, b'q'.into(), ALT), to(WM_KEYUP, b'Q'.into(), 0)), (For::Nobody, For::Nobody));
        assert_eq!((to(WM_SYSKEYDOWN, 0x79, 0), to(WM_KEYDOWN, 0x78, 0), to(WM_KEYUP, 0x78, 0)), (For::Opening, For::Figures, For::Nobody));
        assert_eq!([(WM_KEYDOWN, 0x57), (WM_KEYUP, 0x57), (WM_SYSKEYDOWN, 0x73)].map(|(m, vk)| meant(m, vk, 0, false)), [For::Windows; 3]);
        // Without the thread nobody would close it again.
        assert!(!message(std::ptr::null_mut(), WM_KEYDOWN, 0x79, 0) && !open());
    }

    #[test]
    fn a_pad_goes_through_the_menu() {
        let (mut pads, t) = (Pads::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(pads.read(pad::A | pad::DOWN, at(0)), None, "held since before the menu");
        assert_eq!(pads.read(pad::A, at(10)), None);
        assert_eq!(pads.read(pad::DOWN, at(20)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN, at(300)), None);
        assert_eq!(pads.read(pad::DOWN, at(371)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN, at(400)), None);
        assert_eq!(pads.read(pad::DOWN, at(465)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN | pad::B, at(470)), Some(Do::Back));
        assert_eq!(pads.read(0, at(480)), None);
        assert_eq!(pads.read(0, at(900)), None);
        let stick = |left_x, left_y| Pads::buttons(&pad::PadState { left_x, left_y, buttons: pad::X, ..Default::default() });
        assert_eq!([stick(0.0, 0.9), stick(-0.7, 0.3), stick(0.5, -0.5)], [pad::X | pad::UP, pad::X | pad::LEFT, pad::X]);
    }
}
