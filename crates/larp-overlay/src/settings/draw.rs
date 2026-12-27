use super::layout::*;
use super::{Control, Row, Setting, SettingsView, Target, SIZE};
use crate::text::{baseline, fit, measure, Face, TextStyle};
use crate::widgets::{self, ButtonLook, Stepper};
use crate::{Canvas, Picture, Point, Rect, Rgb, Theme};

pub(super) fn panel(view: &SettingsView, theme: &Theme, scale: f32, opacity: u32) -> Picture {
    let mut canvas = Canvas::panel(SIZE, scale, theme.bg, opacity);
    pages(&mut canvas, theme, view);
    runs(&mut canvas, theme, view);
    list(&mut canvas, theme, view);
    if view.info != Default::default() {
        info(&mut canvas, theme, view);
    }
    footer(&mut canvas, theme, view);
    canvas.outline(PANEL, ROUND, 1.0, theme.line);
    canvas.outline(RAIL, RAIL.width / 2.0, 1.0, theme.line);
    canvas.finish_panels(&[(RAIL, RAIL.width / 2.0), (PANEL, ROUND)])
}

fn text(c: &mut Canvas, x: f32, y: f32, s: &str, style: TextStyle, colour: Rgb) -> f32 {
    c.text(Point::new(x, baseline(y, style)), s, style, colour)
}

fn centred(c: &mut Canvas, rect: Rect, s: &str, style: TextStyle, colour: Rgb) {
    let s = fit(s, style, rect.width);
    text(c, rect.center().x - measure(&s, style) / 2.0, rect.center().y, &s, style, colour);
}

fn pages(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    c.fill(Rect::new(SIDE, 0.0, 1.0, SIZE.height), t.line);
    widgets::logo(c, t, Point::new(LOGO.x, LOGO.y), LOGO.width);
    text(c, NAME_X, 34.0, "Flamingo", TextStyle::new(Face::Bold, 21.0), t.fg);
    let hover = view.hover == Some(Target::Close);
    if hover {
        c.circle(CLOSE.center(), CLOSE.width / 2.0, t.hover);
    }
    let (m, r) = (CLOSE.center(), 4.5);
    for d in [1.0, -1.0] {
        c.line(&[Point::new(m.x - r, m.y - r * d), Point::new(m.x + r, m.y + r * d)], 1.6, if hover { t.fg } else { t.muted });
    }
    c.fill(rule(NAME_X, 62.0, SIDE - 20.0), t.line);
    c.fill(rule(12.0, 62.0, 50.0), t.line);
    for (i, name) in view.tabs.iter().enumerate() {
        let (rect, chosen) = (rail(view, i), i == view.tab);
        if chosen || view.hover == Some(Target::Tab(i)) {
            c.surface(rect, rect.height / 2.0, if chosen { t.active() } else { t.surface });
        }
        let m = rect.center();
        crate::icons::page(c, name, Rect::new(m.x - 10.0, m.y - 10.0, 20.0, 20.0), if chosen { t.accent } else { t.fg });
    }

    let side = side(view);
    let open = part_of(view);
    let groups: Vec<_> = side.iter().filter(|(what, _)| matches!(what, Side::Part(_))).collect();
    if let [(_, first), ..] = groups[..] {
        let last = groups[groups.len() - 1].1;
        c.fill(Rect::new(PARTS_X, first.y + 3.0, 1.0, last.bottom() - first.y - 6.0), t.line_strong);
    }
    for (what, rect) in &side {
        let y = rect.center().y;
        match *what {
            Side::Page(i) => {
                let chosen = i == view.tab;
                if chosen {
                    c.rounded(*rect, rect.height / 2.0, t.accent);
                } else if view.hover == Some(Target::Tab(i)) {
                    c.surface(*rect, rect.height / 2.0, t.surface);
                }
                let ink = if chosen { t.on_accent } else { t.fg };
                crate::icons::page(c, &view.tabs[i], Rect::new(rect.x + 16.0, y - 10.0, 20.0, 20.0), ink);
                text(c, rect.x + 48.0, y, &fit(&view.tabs[i], TAB, rect.width - 60.0), TAB, ink);
                if view.split.get(i) == Some(&true) {
                    let m = Point::new(rect.right() - 18.0, y);
                    c.line(&[Point::new(m.x - 4.5, y), Point::new(m.x + 4.5, y)], 1.4, ink);
                    if !chosen {
                        c.line(&[Point::new(m.x, y - 4.5), Point::new(m.x, y + 4.5)], 1.4, ink);
                    }
                }
            }
            Side::Part(row) => {
                let Row::Heading { title, .. } = &view.rows[row] else { continue };
                let chosen = open == Some(row);
                if chosen || view.hover == Some(Target::Part(row)) {
                    c.surface(Rect { y: rect.y + 1.0, height: rect.height - 2.0, ..*rect }, rect.height / 2.0, t.surface);
                }
                text(c, rect.x + 11.0, y, &fit(title, PART, rect.width - 20.0), PART, if chosen { t.fg } else { t.muted });
            }
        }
    }
}

/// How fast the game runs, what holds it up, and the card's memory.
fn runs(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    if view.fps.is_none() && view.vram.is_none() {
        return;
    }
    c.fill(rule(RUNS.x, RUNS.y - 8.0, RUNS.right()), t.line);
    if let Some(fps) = view.fps.filter(|v| v.is_finite() && *v >= 0.0) {
        let style = TextStyle::new(Face::SemiBold, 22.0);
        let end = RUNS.x + text(c, RUNS.x, RUNS.y + 12.0, &format!("{fps:.0}"), style, t.fg);
        text(c, end + 6.0, RUNS.y + 14.0, "FPS", VALUE, t.muted);
    }
    if let Some(limit) = &view.limiter {
        let colour = if limit.urgent { t.warn } else { t.muted };
        let small = TextStyle::new(Face::Regular, 13.0);
        for (i, line) in crate::text::wrap(&limit.headline, small, RUNS.width, 1).iter().enumerate() {
            text(c, RUNS.x, RUNS.y + 36.0 + i as f32 * 17.0, line, small, colour);
        }
    }
    if let Some(memory) = &view.vram {
        let small = TextStyle::new(Face::SemiBold, 13.0);
        let gb = |bytes: u64| bytes as f64 / 1_073_741_824.0;
        let limit = memory.target.filter(|&n| n > 0).unwrap_or(memory.budget);
        let says = if limit > 0 { format!("{:.1} of {:.1} GB", gb(memory.used), gb(limit)) } else { format!("{:.1} GB", gb(memory.used)) };
        text(c, BAR.right() - measure(&says, small), RUNS.y + 14.0, &says, small, t.fg);
        let part = memory.used as f32 / limit.max(memory.used).max(1) as f32;
        c.rounded(BAR, BAR.height / 2.0, t.line_strong);
        let colour = if limit > 0 && memory.used > limit { t.warn } else { t.accent };
        c.rounded(Rect { width: BAR.width * part, ..BAR }, BAR.height / 2.0, colour);
    }
}

fn list(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    let list = List::new(view);
    c.clipped(LIST, |c| {
        for (i, rect, line) in list.visible_rows() {
            match &view.rows[i] {
                Row::Heading { title, major, .. } => {
                    let style = TITLE;
                    // Wait until the heading clears the footer, including descenders.
                    let y = rect.y + line.title_middle;
                    if y + NOTE_HEIGHT / 2.0 > LIST.bottom() {
                        break;
                    }
                    let right = rect.right() - (LABEL_X - rect.x);
                    if *major {
                        c.fill(rule(LABEL_X, rect.y, right), t.line);
                    } else if i > 0 && matches!(view.rows[i - 1], Row::Setting(_)) {
                        c.fill(rule(LABEL_X, rect.y - 13.0, right), t.line);
                    }
                    let n = view.rows[i + 1..].iter().take_while(|r| matches!(r, Row::Setting(_))).count();
                    if n > 0 {
                        let says = format!("({n})");
                        text(c, right - measure(&says, VALUE), y, &says, VALUE, t.muted);
                    }
                    text(c, LABEL_X, y, &fit(title, style, right - LABEL_X - 50.0), style, t.fg);
                    let mut y = rect.y + line.note_top;
                    for note in &line.notes {
                        text(c, LABEL_X, y + NOTE_HEIGHT / 2.0, note, NOTE, t.muted);
                        y += NOTE_HEIGHT;
                    }
                }
                Row::Setting(setting) => row(c, t, view, i, rect, setting),
            }
        }
    });
    if let Some(thumb) = list.thumb() {
        let hover = matches!(view.hover, Some(Target::Scrollbar(_)));
        c.rounded(thumb, 2.0, if hover { t.muted } else { t.line_strong });
    }
}

fn row(c: &mut Canvas, t: &Theme, view: &SettingsView, i: usize, rect: Rect, setting: &Setting) {
    let selected = view.selected == i;
    if selected {
        c.surface(rect, rect.height / 2.0, t.surface);
    }
    let y = rect.center().y;
    let control = control_rect(&setting.control, y);
    let label = label(setting, control);
    text(c, LABEL_X, y, &label.text, LABEL, t.fg);
    if let (Some(tag), Some(bounds)) = (&setting.tag, label.tag) {
        let (line, ink) = if tag.warn { (t.warn, t.warn) } else { (t.line_strong, t.muted) };
        c.outline(bounds, bounds.height / 2.0, 1.0, line);
        centred(c, bounds.inset(4.0), &tag.text, TAG, ink);
    }
    if let Some(dot) = label.dot {
        c.circle(dot, DOT_RADIUS, t.accent);
    }

    let hover = view.hover;
    let pressed = hover == Some(Target::Press(i));
    match &setting.control {
        Control::Stepper { value, index, count } => {
            let hover = match hover {
                Some(Target::Previous(n)) if n == i => -1,
                Some(Target::Next(n)) if n == i => 1,
                _ => 0,
            };
            let stepper = Stepper {
                value, previous: *index > 0, next: *index < count.saturating_sub(1), hover,
            };
            widgets::stepper(c, t, control, &stepper);
        }
        Control::Switch(on) => {
            if hover == Some(Target::Switch(i)) {
                c.rounded(highlight(control), 16.0, t.hover);
            }
            widgets::switch(c, t, control, *on);
        }
        Control::Slider { value, fraction } => {
            if matches!(hover, Some(Target::Slider(n, _)) if n == i) {
                c.rounded(highlight(control), 7.0, t.hover);
            }
            widgets::slider(c, t, control, *fraction);
            let bounds = slider_value(control);
            let s = fit(value, VALUE, bounds.width);
            text(c, bounds.right() - measure(&s, VALUE), y, &s, VALUE, t.fg);
        }
        Control::Key { text, listening } => {
            let look = if *listening { ButtonLook::Listening } else { ButtonLook::Key };
            widgets::button(c, t, control, text, look, pressed, selected);
        }
        Control::Pad { buttons, look, listening } => {
            let text = pad_text(buttons, *listening);
            let look_of = if *listening { ButtonLook::Listening } else { ButtonLook::Key };
            widgets::button(c, t, control, text, look_of, pressed, selected);
            if text.is_empty() {
                let wide = crate::pad::row_width(buttons, *look, PAD_ICON, PAD_GAP);
                let x = control.center().x - wide / 2.0;
                crate::pad::draw_row(c, x, control.center().y, PAD_ICON, PAD_GAP, buttons, *look);
            }
        }
        Control::Button(text) => widgets::button(c, t, control, text, ButtonLook::Plain, pressed, selected),
        Control::Fixed(value) => centred(c, control, value, VALUE, t.muted),
    }
}

fn info(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    let card = InfoCard::new(view);
    c.fill(rule(INFO.x, INFO.y, INFO.right()), t.line);
    text(c, INFO.x, card.title_y + TITLE_HEIGHT / 2.0, &card.title, TITLE, t.fg);
    for (top, lines, ink) in [(card.notice_y, &card.notice, t.warn), (card.about_y, &card.about, t.muted)] {
        for (i, line) in lines.iter().enumerate() {
            text(c, INFO.x, top + (i as f32 + 0.5) * NOTE_HEIGHT, line, BODY, ink);
        }
    }
    let r = card.facts;
    let style = TextStyle::new(Face::SemiBold, BODY.size);
    for (i, (label, value)) in view.info.facts.iter().take(card.fact_count).enumerate() {
        let y = r.y + (i as f32 + 0.5) * FACT_HEIGHT;
        let width = text(c, r.x, y, &fit(label, BODY, r.width / 2.0), BODY, t.muted);
        let value = fit(value, style, r.width - width - 14.0);
        text(c, r.right() - measure(&value, style), y, &value, style, t.fg);
    }
    if let Some(rect) = card.reset {
        widgets::button(c, t, rect, RESET, ButtonLook::Plain, view.hover == Some(Target::Reset), false);
    }
}

fn footer(c: &mut Canvas, t: &Theme, view: &SettingsView) {
    c.fill(rule(EDGE, FOOT.y, SIZE.width - 28.0), t.line);
    let style = TextStyle::new(Face::SemiBold, 14.0);
    let y = FOOT.center().y;
    let version = fit(&view.version, style, 240.0);
    let left = EDGE + text(c, EDGE, y, &version, style, t.muted) + if version.is_empty() { 0.0 } else { 22.0 };
    let mut x = FOOT.right() - 28.0;
    for hint in view.hints.iter().rev() {
        let start = x - widgets::key_hint_width(hint);
        if start < left {
            break;
        }
        widgets::key_hint(c, t, Point::new(start, y), hint);
        x = start - 15.0;
    }
    if let Some(status) = &view.status {
        let s = fit(&status.text, style, (x - left - 7.0).max(0.0));
        text(c, left, y, &s, style, if status.problem { t.danger } else { t.fg });
    }
}
