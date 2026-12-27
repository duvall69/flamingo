//! Coordinates are in panel units. List rows stay in content coordinates
//! until visible_rows translates them for both drawing and pointer input.

use super::{Control, Info, Row, Setting, SettingsView, Target, SIZE};
use crate::text::{fit, measure, wrap, Face, TextStyle};
use crate::{widgets, Point, Rect};

/// The pages' pictures, in a panel of their own beside the other.
pub(super) const RAIL: Rect = Rect::new(0.0, 0.0, 62.0, SIZE.height);
const LEFT: f32 = 76.0;
pub(super) const PANEL: Rect = Rect::new(LEFT, 0.0, SIZE.width - LEFT, SIZE.height);
/// How round the panel is.
pub(super) const ROUND: f32 = 28.0;
/// The pages stand at the left, the open one's groups under it.
pub(super) const SIDE: f32 = LEFT + 244.0;
pub(super) const LOGO: Rect = Rect::new(12.0, 14.0, 38.0, 38.0);
pub(super) const NAME_X: f32 = LEFT + 22.0;
pub(super) const CLOSE: Rect = Rect::new(17.0, SIZE.height - 48.0, 28.0, 28.0);
const TABS_TOP: f32 = 76.0;
const TAB_HEIGHT: f32 = 34.0;
const TAB_GAP: f32 = 2.0;
const PART_HEIGHT: f32 = 27.0;
/// Where the line beside the groups stands.
pub(super) const PARTS_X: f32 = LEFT + 36.0;
pub(super) const TAB: TextStyle = TextStyle::new(Face::SemiBold, 15.5);
pub(super) const PART: TextStyle = TextStyle::new(Face::Regular, 14.0);
pub(super) const TITLE: TextStyle = TextStyle::new(Face::Bold, 16.5);
pub(super) const NOTE: TextStyle = TextStyle::new(Face::Regular, 14.0);
pub(super) const VALUE: TextStyle = TextStyle::new(Face::SemiBold, 15.0);
pub(super) const BODY: TextStyle = TextStyle::new(Face::Regular, 14.0);
pub(super) const RESET: &str = "Reset";

const FOOT_HEIGHT: f32 = 46.0;
pub(super) const EDGE: f32 = SIDE + 28.0;
pub(super) const FOOT: Rect = Rect::new(SIDE, SIZE.height - FOOT_HEIGHT, SIZE.width - SIDE, FOOT_HEIGHT);
/// What the chosen option does, under the list.
const INFO_HEIGHT: f32 = 122.0;
pub(super) const INFO: Rect = Rect::new(EDGE, FOOT.y - INFO_HEIGHT, SIZE.width - 28.0 - EDGE, INFO_HEIGHT);
/// How the game runs, at the left below.
const RUNS_HEIGHT: f32 = 62.0;
pub(super) const RUNS: Rect = Rect::new(LEFT + 22.0, SIZE.height - 16.0 - RUNS_HEIGHT, SIDE - LEFT - 44.0, RUNS_HEIGHT);
pub(super) const BAR: Rect = Rect::new(RUNS.x, RUNS.bottom() - 10.0, RUNS.width, 6.0);

/// What a row of the pages' column is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Side {
    Page(usize),
    /// A group of the open page: its heading's row.
    Part(usize),
}

/// The groups of the open page that have something in them.
fn parts(view: &SettingsView) -> impl Iterator<Item = usize> + '_ {
    view.rows.windows(2).enumerate().filter(|(_, two)| matches!(two, [Row::Heading { .. }, Row::Setting(_)])).map(|(i, _)| i)
}

/// The group the chosen option is in.
pub(super) fn part_of(view: &SettingsView) -> Option<usize> {
    parts(view).take_while(|&i| i < view.selected).last()
}

/// Where a page's picture stands in the rail.
pub(super) fn rail(view: &SettingsView, page: usize) -> Rect {
    let step = ((CLOSE.y - 12.0 - TABS_TOP) / view.tabs.len().max(1) as f32).min(48.0);
    Rect::new(11.0, TABS_TOP + page as f32 * step, 40.0, 40.0)
}

pub(super) fn side(view: &SettingsView) -> Vec<(Side, Rect)> {
    let mut out = Vec::with_capacity(view.tabs.len() + 12);
    let bottom = if view.fps.is_some() || view.vram.is_some() { RUNS.y - 12.0 } else { SIZE.height - 16.0 };
    let pages = view.tabs.len() as f32 * (TAB_HEIGHT + TAB_GAP) + 10.0;
    // (Closer together where a page has many groups: all of them stay in sight.)
    let n = parts(view).count();
    let each = ((bottom - TABS_TOP - pages) / n.max(1) as f32).clamp(19.0, PART_HEIGHT);
    let mut y = TABS_TOP;
    for page in 0..view.tabs.len() {
        out.push((Side::Page(page), Rect::new(LEFT + 12.0, y, SIDE - LEFT - 24.0, TAB_HEIGHT)));
        y += TAB_HEIGHT + TAB_GAP;
        if page == view.tab && n > 1 {
            y += 2.0;
            for row in parts(view) {
                out.push((Side::Part(row), Rect::new(PARTS_X + 10.0, y, SIDE - 12.0 - PARTS_X - 10.0, each)));
                y += each;
            }
            y += 6.0;
        }
    }
    out
}

pub(super) const LIST: Rect = Rect::new(SIDE + 14.0, 14.0, SIZE.width - 26.0 - (SIDE + 14.0), INFO.y - 8.0 - 14.0);
const ROW_WIDTH: f32 = LIST.width;
const RIGHT: f32 = LIST.right() - 14.0;
const VALUE_RIGHT: f32 = RIGHT - 4.0;
const VALUE_GAP: f32 = 13.0;
const ROW_HEIGHT: f32 = 41.0;
const BUTTON_HEIGHT: f32 = 32.0;
const CONTROL_WIDTH: f32 = 236.0;
pub(super) const LABEL_X: f32 = EDGE;
pub(super) const NOTE_HEIGHT: f32 = 19.0;
pub(super) const TRACK: Rect = Rect::new(LIST.right() + 4.0, LIST.y, 14.0, LIST.height);

pub(super) struct List {
    rows: Vec<Line>,
    pub most: f32,
    pub scroll: f32,
}

pub(super) struct Line {
    rect: Rect,
    reveal_from: usize,
    pub notes: Vec<String>,
    pub title_middle: f32,
    pub note_top: f32,
}

impl List {
    pub fn new(view: &SettingsView) -> Self {
        let mut top = 4.0;
        let mut rows = Vec::with_capacity(view.rows.len());
        let mut reveal_from = 0;
        for (index, row) in view.rows.iter().enumerate() {
            // A section heading and its first group can be consecutive.
            if index > 0 && matches!(view.rows[index - 1], Row::Setting(_)) {
                reveal_from = index;
            }
            let mut notes = Vec::new();
            let (mut title_middle, mut note_top) = (0.0, 0.0);
            let height = match row {
                Row::Setting(_) => ROW_HEIGHT,
                Row::Heading { major, note, .. } => {
                    let gap = if *major { 24.0 } else if index == 0 { 2.0 } else { 24.0 };
                    top += gap;
                    let (offset, title_height, after) = if *major { (19.0, 24.0, 2.0) } else { (0.0, 20.0, 4.0) };
                    title_middle = offset + title_height / 2.0;
                    note_top = offset + title_height + after;
                    let mut height = note_top;
                    if let Some(note) = note {
                        notes = wrap(note, NOTE, LIST.width - 40.0, 8);
                        height += notes.len() as f32 * NOTE_HEIGHT + 8.0;
                    }
                    height
                }
            };
            let rect = Rect::new(LIST.x, top, ROW_WIDTH, height);
            rows.push(Line { rect, reveal_from, notes, title_middle, note_top });
            top = rect.bottom();
        }
        let most = (top + 16.0 - LIST.height).max(0.0);
        Self { rows, most, scroll: view.scroll.clamp(0.0, most) }
    }

    pub fn visible_rows(&self) -> impl Iterator<Item = (usize, Rect, &Line)> {
        self.rows.iter().enumerate()
            .skip_while(|(_, line)| line.rect.bottom() <= self.scroll)
            .take_while(|(_, line)| line.rect.y < self.scroll + LIST.height)
            .map(|(i, line)| (i, Rect { y: LIST.y + line.rect.y - self.scroll, ..line.rect }, line))
    }

    pub fn scroll_to(&self, index: usize) -> f32 {
        let Some(line) = self.rows.get(index) else { return self.scroll };
        if line.reveal_from == 0 {
            return 0.0;
        }
        let top = self.rows[line.reveal_from].rect.y - 40.0;
        let bottom = line.rect.bottom() + 20.0 - LIST.height;
        self.scroll.min(top).max(bottom).clamp(0.0, self.most)
    }

    pub fn scroll_to_part(&self, index: usize) -> f32 {
        self.rows.get(index).map_or(0.0, |line| (line.rect.y - 6.0).clamp(0.0, self.most))
    }

    pub fn thumb(&self) -> Option<Rect> {
        if self.most <= 0.0 {
            return None;
        }
        let height = (TRACK.height * LIST.height / (LIST.height + self.most)).max(24.0);
        let y = TRACK.y + self.scroll / self.most * (TRACK.height - height);
        Some(Rect::new(TRACK.center().x - 2.0, y, 4.0, height))
    }

    pub fn scroll_at(&self, at: Point) -> f32 {
        let Some(thumb) = self.thumb() else { return 0.0 };
        let first = TRACK.y + thumb.height / 2.0;
        let last = TRACK.bottom() - thumb.height / 2.0;
        let fraction = (at.y - first) / (last - first);
        fraction.clamp(0.0, 1.0) * self.most
    }
}

pub(super) fn control_rect(control: &Control, middle: f32) -> Rect {
    let place = |x: f32, width, height| Rect::new(x - width, middle - height / 2.0, width, height);
    match control {
        Control::Switch(_) => place(VALUE_RIGHT, 42.0, 24.0),
        // Reserve the widest readout so the track stays put during a drag.
        Control::Slider { .. } => place(VALUE_RIGHT - measure("4000 nits", VALUE).ceil() - VALUE_GAP, 190.0, 24.0),
        Control::Key { text, .. } => {
            place(RIGHT, (measure(text, VALUE) + 24.0).clamp(120.0, CONTROL_WIDTH), BUTTON_HEIGHT)
        }
        Control::Pad { buttons, look, listening } => {
            let inside = if *listening || buttons.is_empty() {
                measure(pad_text(buttons, *listening), VALUE)
            } else {
                crate::pad::row_width(buttons, *look, PAD_ICON, PAD_GAP)
            };
            place(RIGHT, (inside + 24.0).clamp(120.0, CONTROL_WIDTH), BUTTON_HEIGHT)
        }
        Control::Button(text) => place(RIGHT, button_width(text), BUTTON_HEIGHT),
        _ => place(RIGHT, CONTROL_WIDTH, BUTTON_HEIGHT),
    }
}

/// How high a button's picture is in a [`Control::Pad`], and the room between two.
pub(super) const PAD_ICON: f32 = 26.0;
pub(super) const PAD_GAP: f32 = 5.0;

/// What a [`Control::Pad`] says instead of pictures.
pub(super) fn pad_text(buttons: &[u8], listening: bool) -> &'static str {
    if listening {
        "Press a button"
    } else if buttons.is_empty() {
        "None"
    } else {
        ""
    }
}

fn button_width(text: &str) -> f32 {
    (measure(text, crate::widgets::BUTTON_STYLE) + 30.0).min(CONTROL_WIDTH)
}

pub(super) fn slider_value(track: Rect) -> Rect {
    let x = track.right() + VALUE_GAP;
    Rect::new(x, track.y, VALUE_RIGHT - x, track.height)
}

pub(super) const TAG: TextStyle = TextStyle::new(Face::SemiBold, 12.5);
pub(super) const LABEL: TextStyle = TextStyle::new(Face::Regular, 15.5);

pub(super) struct Label {
    pub text: String,
    pub tag: Option<Rect>,
    pub dot: Option<Point>,
}

pub(super) fn label(setting: &Setting, control: Rect) -> Label {
    const TAG_GAP: f32 = 10.0;
    const DOT_GAP: f32 = 9.0;
    let tag_width = setting.tag.as_ref().map(|s| (measure(&s.text, TAG) + 14.0).min(150.0));
    let extra = tag_width.map_or(0.0, |w| w + TAG_GAP)
        + if setting.changed { DOT_GAP + 2.0 * DOT_RADIUS } else { 0.0 };
    let text = fit(&setting.label, LABEL, control.x - LABEL_X - 16.0 - extra);
    let x = LABEL_X + measure(&text, LABEL);
    let y = control.center().y;
    let tag = tag_width.map(|w| Rect::new(x + TAG_GAP, y - 10.0, w, 20.0));
    let dot = setting.changed.then(|| Point::new(tag.map_or(x, |r| r.right()) + DOT_GAP + DOT_RADIUS, y));
    Label { text, tag, dot }
}

pub(super) const DOT_RADIUS: f32 = 3.5;

pub(super) fn rule(x: f32, y: f32, right: f32) -> Rect {
    Rect::new(x, y, right - x, 1.0)
}

pub(super) fn highlight(rect: Rect) -> Rect {
    Rect::new(rect.x - 3.0, rect.y - 3.0, rect.width + 6.0, rect.height + 6.0)
}

pub(super) fn target(view: &SettingsView, at: Point) -> Option<Target> {
    if CLOSE.contains(at) {
        return Some(Target::Close);
    }
    if at.x < LEFT {
        return (0..view.tabs.len()).find(|&i| rail(view, i).contains(at)).map(Target::Tab);
    }
    if at.x < SIDE {
        return side(view).into_iter().find(|(_, rect)| rect.contains(at)).map(|(what, _)| match what {
            Side::Page(i) => Target::Tab(i),
            Side::Part(row) => Target::Part(row),
        });
    }
    if view.info.reset && InfoCard::new(view).reset.is_some_and(|r| r.contains(at)) {
        return Some(Target::Reset);
    }
    if !LIST.contains(at) && !TRACK.contains(at) {
        return None;
    }
    let list = List::new(view);
    if TRACK.contains(at) && list.most > 0.0 {
        return Some(Target::Scrollbar(list.scroll_at(at)));
    }
    let (i, row, _) = list.visible_rows().find(|(_, rect, _)| rect.contains(at))?;
    let Row::Setting(setting) = &view.rows[i] else { return None };
    let rect = control_rect(&setting.control, row.center().y);
    if rect.contains(at) {
        match setting.control {
            Control::Stepper { index, count, .. } => {
                let parts = widgets::stepper_parts(rect);
                if index > 0 && parts.previous.contains(at) {
                    return Some(Target::Previous(i));
                }
                if index < count.saturating_sub(1) && parts.next.contains(at) {
                    return Some(Target::Next(i));
                }
            }
            Control::Switch(_) => return Some(Target::Switch(i)),
            Control::Slider { .. } => return Some(Target::Slider(i, widgets::slider_fraction(rect, at.x))),
            Control::Key { .. } | Control::Pad { .. } | Control::Button(_) => return Some(Target::Press(i)),
            Control::Fixed(_) => {}
        }
    }
    Some(Target::Row(i))
}

pub(super) const TITLE_HEIGHT: f32 = 22.0;
pub(super) const FACT_HEIGHT: f32 = 20.0;
const FACTS_WIDTH: f32 = 250.0;

/// What there is to say of the chosen option: words at the left, facts and the way back at the right.
pub(super) struct InfoCard {
    pub title: String,
    pub notice: Vec<String>,
    pub about: Vec<String>,
    pub title_y: f32,
    pub notice_y: f32,
    pub about_y: f32,
    pub facts: Rect,
    pub fact_count: usize,
    pub reset: Option<Rect>,
}

impl InfoCard {
    pub fn new(view: &SettingsView) -> Self {
        let Info { title, notice, about, facts, reset } = &view.info;
        let width = INFO.width - FACTS_WIDTH - 36.0;
        let title = fit(title, TITLE, width);
        let title_y = INFO.y + 11.0;
        let notice_y = title_y + TITLE_HEIGHT + 1.0;
        // The notice matters more: the description has what room is left.
        let room = ((INFO.bottom() - 4.0 - notice_y) / NOTE_HEIGHT) as usize;
        let notice = wrap(notice.as_deref().unwrap_or_default(), BODY, width, room);
        let about_y = notice_y + notice.len() as f32 * NOTE_HEIGHT;
        let left = room - notice.len();
        let about = if left == 0 { Vec::new() } else { wrap(about, BODY, width, left) };
        let at = Rect::new(INFO.right() - FACTS_WIDTH, title_y, FACTS_WIDTH, 0.0);
        let reset = reset.then(|| {
            let width = button_width(RESET);
            Rect::new(INFO.right() - width, INFO.bottom() - BUTTON_HEIGHT - 6.0, width, BUTTON_HEIGHT)
        });
        let end = reset.map_or(INFO.bottom() - 4.0, |r| r.y - 4.0);
        let fact_count = facts.len().min(((end - at.y) / FACT_HEIGHT) as usize);
        let facts = Rect { height: fact_count as f32 * FACT_HEIGHT, ..at };
        Self { title, notice, about, title_y, notice_y, about_y, facts, fact_count, reset }
    }
}
