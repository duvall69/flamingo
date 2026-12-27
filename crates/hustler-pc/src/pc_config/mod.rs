//! Flamingo: the player's settings in the game's own Settings screen, opened by an entry of its own below Settings in the pause menu
//! (`bbc_mods::pause_entries`, after fxceless's bbc-mods), in short tabs. F10 keeps everything.
//!
//! `LARP_NATIVE_PC_CONFIG=0` leaves it out.
//!
//! Every row is an option of [`settings`], or one of `bindings.ini` ([`controls`]): the same value, the same file, the same names as in F10. What
//! stands where is [`rows`]; an option that does nothing on this PC has no row. A change waits for *Apply* in the footer, so
//! several have the engine make its pictures anew once, not at each notch of a slider. The game's thread for its interface only notes a change; a
//! thread of our own writes it.
mod rows;

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use bbc_mods::native_screen;
use bbc_mods::switches::{self, HostRow, HostScreen, HostSection, HostTab};
use larp_game::settings::When;

use crate::panels::{self, controls};
use crate::settings;
use rows::TABS;

/// The footer's text of *Restore All* with the prompt for the game behind the menu before it: the title draws the button of an input it is
/// given by name in a text, in the look of what is in use (the right stick, or the key bound to it).
const SHOW_GAME: &std::ffi::CStr = c"Show Game ~INPUT_FRONTEND_RS~    Restore All";

/// What a row is about: an option of `settings.ini`, or one of `bindings.ini`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Of {
    Settings(&'static str),
    Controls(&'static str),
}

/// A row as it is now.
#[derive(Clone, Debug, PartialEq)]
struct Now {
    label: String,
    about: String,
    values: Vec<String>,
    current: usize,
    default: usize,
    /// The value that means on, of an option that is only on or off.
    on: Option<usize>,
    /// Why it cannot be changed, if so.
    locked: Option<String>,
    /// A change counts from the next start on.
    restart: bool,
    /// The engine makes its pictures anew for a change.
    anew: bool,
}

/// A row of the table by what the settings have for it, named as in F10; `None`: it does nothing here.
fn now(has: Option<&(settings::Shown, bool)>) -> Option<Now> {
    let (o, works) = has?;
    if !works {
        return None;
    }
    let named = |text: &str| panels::choice_name(o.def, text);
    let usual = if o.usual.is_empty() { "Default".to_owned() } else { format!("Default ({})", named(&o.usual)) };
    let all = std::iter::once(usual).chain(o.def.choices.iter().map(|c| named(c.text))).collect();
    let (values, current, locked) = match &o.fixed {
        Some((value, by)) => (vec![named(value)], 0, Some(format!("Fixed by {by} for this start"))),
        None => (all, o.pick.map_or(0, |pick| pick + 1), None),
    };
    Some(Now {
        label: panels::option_name(o.def).into(),
        about: o.def.about.into(),
        values,
        current,
        default: 0,
        on: None,
        locked,
        restart: matches!(o.def.when, When::Start(_)),
        anew: o.def.when == When::Reset,
    })
}

fn control(c: controls::Now) -> (Of, Now) {
    let on = (c.values == ["off", "on"]).then_some(1);
    let now = Now {
        label: c.label.into(),
        about: c.about.into(),
        values: c.values,
        current: c.at,
        default: c.usual,
        on,
        locked: None,
        restart: c.restart,
        anew: false,
    };
    (Of::Controls(c.key), now)
}

/// Every row there is, in the table's order and then those of keyboard and mouse: a row's number is its place here.
fn all() -> Vec<(Of, Now)> {
    let keys: Vec<&'static str> = TABS.iter().flat_map(|t| t.sections).flat_map(|s| s.rows).copied().collect();
    let has = settings::named_shown(&keys);
    let of_table = keys.iter().zip(&has).filter_map(|(key, has)| Some((Of::Settings(key), now(has.as_ref())?)));
    of_table.chain(controls::now().into_iter().map(control)).collect()
}

#[derive(Default)]
struct Work {
    /// The rows as last read.
    rows: Vec<(Of, Now)>,
    /// Values chosen and waiting for *Apply*.
    staged: BTreeMap<usize, usize>,
    /// What was refused last, and why, until the next change.
    refused: BTreeMap<usize, String>,
    apply: bool,
    /// The screen was built, and its thread is at work until it closes.
    session: Option<Instant>,
    thread: bool,
}

static WORK: Mutex<Work> = Mutex::new(Work {
    rows: Vec::new(),
    staged: BTreeMap::new(),
    refused: BTreeMap::new(),
    apply: false,
    session: None,
    thread: false,
});
static WAKE: Condvar = Condvar::new();

fn work() -> MutexGuard<'static, Work> {
    WORK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The row as the game's screen shows it: what was chosen, else what is set.
fn host_row(id: usize, w: &Work) -> Option<HostRow> {
    let (_, r) = w.rows.get(id)?;
    let staged = w.staged.get(&id).copied();
    let current = staged.unwrap_or(r.current).min(r.values.len().saturating_sub(1));
    let mut label = r.label.clone();
    if r.on.is_none() {
        label = format!("{label}: {}", r.values.get(current).map_or("", String::as_str));
    }
    if staged.is_some() {
        label.push_str(" *");
    }
    let mut note = if let Some(why) = &r.locked {
        format!("{why}. ")
    } else if let Some(why) = w.refused.get(&id) {
        format!("Not saved: {why}. ")
    } else if staged.is_some() {
        "Waiting for Apply, at the bottom of the screen. ".to_owned()
    } else {
        String::new()
    };
    if r.restart {
        note.push_str("Needs a restart: changes take effect the next time you start the game. ");
    } else if staged.is_some() && r.anew {
        note.push_str("The picture stops for a moment then. ");
    }
    Some(HostRow {
        id,
        label,
        help: note + &r.about,
        values: r.values.clone(),
        current,
        on: r.on,
        default: r.default,
        enabled: r.locked.is_none(),
    })
}

fn tabs() -> Vec<HostTab> {
    let mut w = work();
    w.rows = all();
    if w.session.is_none() {
        w.session = Some(Instant::now());
        start(&mut w);
        WAKE.notify_all();
    }
    arranged(&w)
}

/// The rows there are, under their tabs and sections.
fn arranged(w: &Work) -> Vec<HostTab> {
    let rows_of = |wanted: &dyn Fn(Of) -> bool| -> Vec<HostRow> { (0..w.rows.len()).filter(|&id| wanted(w.rows[id].0)).filter_map(|id| host_row(id, w)).collect() };
    let mut out = Vec::new();
    for tab in TABS {
        let mut sections = Vec::new();
        if tab.controls {
            sections.push(HostSection { title: "Mouse and keyboard".into(), rows: rows_of(&|of| matches!(of, Of::Controls(_))) });
        }
        for section in tab.sections {
            let rows = section.rows.iter().flat_map(|key| rows_of(&|of| of == Of::Settings(key))).collect();
            sections.push(HostSection { title: section.title.into(), rows });
        }
        sections.retain(|s| !s.rows.is_empty());
        if !sections.is_empty() {
            out.push(HostTab { title: tab.title.into(), sections, kbm: &[], hdr: &[] });
        }
    }
    out
}

/// Notes a change (the game's thread for its interface).
fn set(id: usize, value: usize) {
    let mut w = work();
    if let Some(current) = w.rows.get(id).map(|(_, r)| r.current) {
        w.refused.remove(&id);
        if value == current {
            w.staged.remove(&id);
        } else {
            w.staged.insert(id, value);
        }
    }
    WAKE.notify_all();
}

/// *Apply* pressed (the same thread).
fn apply() {
    let mut w = work();
    w.apply = !w.staged.is_empty();
    WAKE.notify_all();
}

fn waiting() -> bool {
    !work().staged.is_empty()
}

/// The rows not at their default as shown, that can be changed: which, what is set, the default.
fn off_default(w: &Work) -> Vec<(usize, usize, usize)> {
    let open = w.rows.iter().enumerate().filter(|(_, (_, r))| r.locked.is_none()).map(|(id, (_, r))| (id, r.current, r.default));
    open.filter(|&(id, now, default)| w.staged.get(&id).copied().unwrap_or(now) != default).collect()
}

fn modified() -> bool {
    !off_default(&work()).is_empty()
}

/// *Restore All*: every row of every tab chosen at its default, waiting for *Apply* as any change.
fn restore_all() {
    stage_defaults(&mut work());
    WAKE.notify_all();
}

fn stage_defaults(w: &mut Work) {
    for (id, now, default) in off_default(w) {
        if now == default {
            w.staged.remove(&id);
        } else {
            w.staged.insert(id, default);
        }
    }
}

/// The changes to save now; what waits for *Apply* is dropped once the screen is closed.
fn due(w: &mut Work, open: bool) -> Vec<(usize, usize)> {
    let list = if std::mem::take(&mut w.apply) { std::mem::take(&mut w.staged).into_iter().collect() } else { Vec::new() };
    if !open {
        w.staged.clear();
        w.refused.clear();
    }
    list
}

fn start(w: &mut Work) {
    if !w.thread {
        w.thread = std::thread::Builder::new().name("pc-config".into()).spawn(run).is_ok();
    }
}

fn run() {
    loop {
        let mut w = work();
        while w.session.is_none() {
            w = WAKE.wait(w).unwrap_or_else(PoisonError::into_inner);
        }
        drop(w);
        let mut seen = false;
        loop {
            let now = Instant::now();
            // The screen is ours a moment after its rows are first asked for.
            seen |= native_screen::host_screen_open();
            let mut w = work();
            let open = native_screen::host_screen_open() || !seen && w.session.is_some_and(|t| now.duration_since(t) < Duration::from_secs(2));
            let list = due(&mut w, open);
            if !open {
                w.session = None;
            }
            drop(w);
            if !list.is_empty() {
                save(&list);
                native_screen::refresh();
            }
            if !open {
                break;
            }
            let w = work();
            drop(WAKE.wait_timeout(w, Duration::from_millis(100)));
        }
    }
}

fn save(list: &[(usize, usize)]) {
    let named: Vec<(usize, Of, usize)> = list.iter().filter_map(|&(id, v)| Some((id, work().rows.get(id)?.0, v))).collect();
    let options: Vec<_> = named.iter().filter_map(|&(_, of, v)| if let Of::Settings(key) = of { Some((key, v.checked_sub(1))) } else { None }).collect();
    let mut refused: BTreeMap<Of, String> = settings::choose_together(&options).into_iter().map(|(key, why)| (Of::Settings(key), why)).collect();
    for &(_, of, v) in &named {
        if let Of::Controls(key) = of
            && let Err(why) = controls::set(key, v)
        {
            refused.insert(of, why);
        }
    }
    tracing::info!(changed = ?named.iter().map(|n| (n.1, n.2)).collect::<Vec<_>>(), ?refused, "Flamingo screen: saved from the pause menu");
    let fresh = all();
    let mut w = work();
    w.rows = fresh;
    for (id, of, _) in named {
        if let Some(why) = refused.get(&of) {
            w.refused.insert(id, why.clone());
        }
    }
}

/// Whether the screen is offered.
fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| wanted(std::env::var("LARP_NATIVE_PC_CONFIG").ok().as_deref()))
}

fn wanted(says: Option<&str>) -> bool {
    says.is_none_or(|v| v.trim() != "0")
}

/// Puts the entry into the game's pause menu, unless it is turned off. Every place in the program is compared first; one that is not as expected leaves the
/// menu as it was, which the log says.
///
/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet.
pub unsafe fn install(base: usize) {
    if enabled() {
        switches::register_pc_config(HostScreen { tabs, set, apply, waiting, restore_all, modified });
        // Y is Apply and X held Restore All; the title has them the other way round.
        larp_core::pad::set_face_swap(native_screen::host_screen_open);
        hustler_input::seethrough::offer(native_screen::host_screen_open, || native_screen::set_restore_all_text(SHOW_GAME));
        // A bar of the title's own Settings goes where the mouse holds it.
        native_screen::set_pull(|| hustler_input::pulled().map(|p| native_screen::Pull { row: p.row, to: p.to, since: p.since }));
        bbc_mods::pause_entries::on_text_lookup(hustler_input::words_looked_up);
        bbc_mods::pause_entries::install(base);
    }
}

#[cfg(test)]
mod tests {
    use larp_game::settings::SETTINGS;

    use super::*;

    /// Rows a tab may have, so none is a long list.
    const MOST_ROWS: usize = 13;

    fn table() -> Vec<&'static str> {
        TABS.iter().flat_map(|t| t.sections).flat_map(|s| s.rows).copied().collect()
    }

    fn row() -> Now {
        Now {
            label: "V-Sync".into(),
            about: "About.".into(),
            values: vec!["default".into(), "off".into(), "on".into()],
            current: 1,
            default: 0,
            on: None,
            locked: None,
            restart: false,
            anew: false,
        }
    }

    fn with(rows: Vec<Now>) -> Work {
        Work { rows: rows.into_iter().map(|r| (Of::Settings("x"), r)).collect(), ..Work::default() }
    }

    #[test]
    fn no_row_is_there_twice_and_the_settings_know_each() {
        let all = table();
        for (i, key) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(key), "{key} twice");
            assert!(SETTINGS.iter().any(|s| s.key == *key), "{key}: the settings do not know it");
        }
    }

    #[test]
    fn no_tab_is_a_long_list() {
        for t in TABS {
            let own = if t.controls { controls::now().len() } else { 0 };
            let rows = own + t.sections.iter().map(|s| s.rows.len()).sum::<usize>();
            assert!((1..=MOST_ROWS).contains(&rows), "{}: {rows} rows", t.title);
        }
    }

    #[test]
    fn an_option_that_does_nothing_here_has_no_row() {
        assert_eq!(now(None), None);
        let def = SETTINGS.iter().find(|s| s.key == "vignette").unwrap();
        let shown = || settings::Shown { def, usual: "off".into(), pick: Some(1), fixed: None };
        assert_eq!(now(Some(&(shown(), false))), None);
        let r = now(Some(&(shown(), true))).unwrap();
        assert_eq!((r.label.as_str(), r.locked, r.current, r.values), ("Vignette", None, 2, vec!["Default (Off)".into(), "Off".into(), "On".into()]));
        // An environment variable says it.
        let r = now(Some(&(settings::Shown { fixed: Some(("on".into(), "LARP_X")), ..shown() }, true))).unwrap();
        assert!(r.values == ["On"] && r.locked.unwrap().contains("LARP_X"));
    }

    #[test]
    fn a_tab_has_its_rows_by_their_own_numbers_and_nothing_empty() {
        let mut w = with(vec![row(), row(), row()]);
        w.rows[0].0 = Of::Settings("ray_reconstruction");
        w.rows[1].0 = Of::Controls("InvertY");
        w.rows[2].0 = Of::Settings("trigger_vibration");
        let tabs = arranged(&w);
        let of: Vec<_> = tabs.iter().map(|t| (t.title.as_str(), t.sections.len(), t.sections[0].rows[0].id)).collect();
        assert_eq!(of, [("Ray Tracing", 1, 0), ("Mouse & Keyboard", 1, 1), ("Controller", 1, 2)]);
    }

    #[test]
    fn it_is_there_unless_it_is_turned_off() {
        assert!(wanted(None) && wanted(Some("1")) && wanted(Some("")));
        assert!(!wanted(Some("0")) && !wanted(Some(" 0 ")));
    }

    #[test]
    fn a_row_shows_what_was_chosen() {
        let mut w = with(vec![row(), Now { restart: true, ..row() }, Now { locked: Some("Fixed".into()), ..row() }]);
        assert_eq!(host_row(0, &w).unwrap().label, "V-Sync: off");
        w.staged.insert(0, 2);
        w.staged.insert(1, 2);
        let r = host_row(0, &w).unwrap();
        assert_eq!((r.label.as_str(), r.current, r.enabled), ("V-Sync: on *", 2, true));
        assert!(!r.help.contains("restart"));
        let help = host_row(1, &w).unwrap().help;
        assert!(help.starts_with("Waiting for Apply") && help.contains("Needs a restart: "));
        let r = host_row(2, &w).unwrap();
        assert!(!r.enabled && r.help.starts_with("Fixed. "));
    }

    #[test]
    fn restore_all_chooses_the_defaults_but_leaves_locked_rows() {
        let mut w = with(vec![row(), Now { locked: Some("held".into()), ..row() }, Now { current: 0, ..row() }]);
        w.staged.insert(2, 1);
        assert_eq!(off_default(&w).len(), 2);
        stage_defaults(&mut w);
        assert_eq!(w.staged, BTreeMap::from([(0, 0)]));
        assert!(off_default(&w).is_empty());
    }

    #[test]
    fn a_change_waits_for_apply_and_is_dropped_when_the_screen_closes() {
        let mut w = Work::default();
        w.staged.insert(4, 1);
        assert!(due(&mut w, true).is_empty());
        w.apply = true;
        assert_eq!(due(&mut w, true), [(4, 1)]);
        assert!(w.staged.is_empty() && !w.apply);
        w.staged.insert(4, 1);
        assert!(due(&mut w, false).is_empty() && w.staged.is_empty());
        // Applied, then closed before it was taken: still saved.
        w.staged.insert(4, 1);
        w.apply = true;
        assert_eq!(due(&mut w, false), [(4, 1)]);
    }
}
