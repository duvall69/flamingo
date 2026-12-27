//! How the game runs, in a corner of the picture (F9): one line, a few numbers, or all of them, on glass as clear as the player wants it.

use crate::canvas::{Canvas, Picture};
use crate::geometry::{Point, Rect, Size};
use crate::icons;
use crate::text::{baseline, measure, Face, TextStyle};
use crate::theme::{Rgb, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Much {
    Line,
    #[default]
    Few,
    All,
}

/// The numbers. Whatever is not known has no line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hud {
    pub much: Much,
    /// Of the engine's own frames, and of what the screen gets where some are generated.
    pub fps: Option<f32>,
    pub shown: Option<f32>,
    pub frame_ms: Option<f32>,
    /// The slowest hundredth, the slowest thousandth and the longest of the last minute, in milliseconds.
    pub slow: Option<[f32; 3]>,
    /// The last frames' times, the oldest first.
    pub last: Vec<f32>,
    /// Percent.
    pub card: Option<f32>,
    /// Bytes: what the game has, and what it may have.
    pub card_memory: Option<[u64; 2]>,
    /// Percent: the game, and everything.
    pub processor: Option<[f32; 2]>,
    /// Bytes: what the game has, and what is free.
    pub memory: Option<[u64; 2]>,
    /// Shaders that are being made.
    pub waiting: u64,
}

const PAD: f32 = 18.0;
const ROW: f32 = 23.0;
/// Where the numbers beside the bird begin.
const NUMBERS: f32 = PAD + 42.0;
const LABEL: TextStyle = TextStyle::new(Face::Regular, 14.0);
const VALUE: TextStyle = TextStyle::new(Face::SemiBold, 14.0);
const LARGE: TextStyle = TextStyle::new(Face::SemiBold, 28.0);
const UNIT: TextStyle = TextStyle::new(Face::SemiBold, 14.0);

/// How warm a number is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Heat {
    Fine,
    Warm,
    Bad,
}

struct Entry {
    icon: Option<&'static str>,
    label: &'static str,
    value: String,
    heat: Heat,
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / f64::from(1 << 30))
}

fn rate(ms: f32) -> String {
    if ms.is_finite() && ms > 0.0 { format!("{:.0}", (1000.0 / ms).min(9999.0)) } else { "-".into() }
}

fn number(fps: Option<f32>) -> String {
    fps.filter(|v| v.is_finite()).map_or("-".into(), |v| format!("{:.0}", v.clamp(0.0, 9999.0)))
}

/// (A limit of so many frames is not held to the microsecond.)
fn pace(ms: f32) -> Heat {
    match ms {
        ..=34.5 => Heat::Fine,
        ..=60.0 => Heat::Warm,
        _ => Heat::Bad,
    }
}

impl Hud {
    fn entries(&self) -> Vec<Entry> {
        let all = self.much == Much::All;
        let icon = |name| all.then_some(name);
        let mut out = Vec::new();
        let mut say = |icon, label, value, heat| out.push(Entry { icon, label, value, heat });
        if !all && let Some(ms) = self.frame_ms {
            say(None, "Frame", format!("{ms:.1} ms"), Heat::Fine);
        }
        if let Some(busy) = self.card {
            say(icon("Screen"), "Graphics card", format!("{busy:.0}%"), Heat::Fine);
        }
        if let Some([has, may]) = self.card_memory {
            let heat = match has as f32 / may.max(1) as f32 {
                ..=0.97 => Heat::Fine,
                ..=1.0 => Heat::Warm,
                _ => Heat::Bad,
            };
            let value = if all { format!("{:.1} of {}", has as f64 / f64::from(1 << 30), gigabytes(may)) } else { gigabytes(has) };
            say(icon("memory"), "Card memory", value, heat);
        }
        if let Some([game, everything]) = self.processor {
            let value = if all { format!("game {game:.0}%, all {everything:.0}%") } else { format!("{everything:.0}%") };
            say(icon("processor"), "Processor", value, Heat::Fine);
        }
        if all {
            if let Some([has, free]) = self.memory {
                let heat = if free < 1 << 30 { Heat::Warm } else { Heat::Fine };
                say(icon("memory"), "Memory", format!("{}, {} free", gigabytes(has), gigabytes(free)), heat);
            }
            if let Some([hundredth, thousandth, longest]) = self.slow {
                say(None, "Slowest 1%", format!("{} FPS", rate(hundredth)), pace(hundredth));
                say(None, "Slowest 0.1%", format!("{} FPS", rate(thousandth)), pace(thousandth));
                say(None, "Longest in a minute", format!("{longest:.0} ms"), pace(longest));
            }
        } else if let Some([hundredth, ..]) = self.slow {
            say(None, "Slowest 1%", format!("{} FPS", rate(hundredth)), pace(hundredth));
        }
        if self.waiting > 0 {
            say(None, "Making shaders", self.waiting.to_string(), Heat::Warm);
        }
        out
    }

    fn graph(&self) -> bool {
        self.much == Much::All && self.last.len() > 1
    }

    /// (Room for three digits, so that nothing moves as they change.)
    fn line_width(&self) -> f32 {
        48.0 + self.rates().iter().map(|(_, unit)| measure("000", VALUE) + 5.0 + measure(unit, LABEL) + 14.0).sum::<f32>() - 14.0 + PAD
    }

    /// Frames a second, each with its name: first what the screen gets where some are generated, then the engine's own.
    fn rates(&self) -> Vec<(String, &'static str)> {
        let shown = self.shown.map(|v| (number(Some(v)), "FG"));
        shown.into_iter().chain([(number(self.fps), "FPS")]).collect()
    }

    pub fn size(&self) -> Size {
        if self.much == Much::Line {
            return Size::new(self.line_width().ceil(), 34.0);
        }
        let entries = self.entries();
        let graph = if self.graph() { 58.0 } else { 0.0 };
        let rows = entries.len() as f32 * ROW;
        let gap = if entries.is_empty() { 0.0 } else { 13.0 };
        // (All of them stand in two parts, with a line between.)
        let parts = entries.iter().any(|e| e.icon.is_some()) && entries.iter().any(|e| e.icon.is_none());
        Size::new(if self.much == Much::All { 320.0 } else { 252.0 }, 62.0 + graph + gap + rows + if parts { 11.0 } else { 0.0 } + 12.0)
    }

    /// All words on it, for tests.
    pub fn words(&self) -> Vec<String> {
        let mut words: Vec<_> = self.rates().into_iter().map(|(n, unit)| format!("{n} {unit}")).collect();
        if self.much != Much::Line {
            words.extend(self.entries().into_iter().map(|e| format!("{}: {}", e.label, e.value)));
        }
        words
    }

    /// `clear`: how much of the picture is seen through it, in percent. On clear glass the letters are light with a shadow, whatever the theme.
    pub fn draw(&self, theme: &Theme, scale: f32, clear: u32) -> Picture {
        let clear = clear.min(100);
        let t = &if clear > 40 && !theme.dark() { Theme::FLAMINGO_NIGHT } else { *theme };
        let t = &if clear > 40 { Theme { muted: t.muted.mix(t.fg, 0.7), line: t.muted, line_strong: t.muted, ..*t } } else { *t };
        let size = self.size();
        let whole = Rect::new(0.0, 0.0, size.width, size.height);
        let mut c = Canvas::glass(size, scale, t.bg, 100 - clear);
        let corner = if self.much == Much::Line { size.height / 2.0 } else { 20.0 };
        if self.much == Much::Line {
            self.line(&mut c, t, whole);
        } else {
            self.card(&mut c, t, whole);
        }
        if clear < 90 {
            c.outline(whole, corner, 1.0, t.line);
        }
        c.finish(corner)
    }

    fn line(&self, c: &mut Canvas, t: &Theme, r: Rect) {
        let y = r.center().y;
        icons::flamingo(c, t, Point::new(14.0, y - 13.0), 26.0);
        let mut x = 48.0;
        for (digits, unit) in self.rates() {
            let end = x + measure("000", VALUE).max(measure(&digits, VALUE));
            right(c, end, y, &digits, VALUE, t.fg);
            x = left(c, end + 5.0, y, unit, LABEL, t.muted) + 14.0;
        }
    }

    fn card(&self, c: &mut Canvas, t: &Theme, r: Rect) {
        let all = self.much == Much::All;
        let far = r.right() - PAD;
        icons::flamingo(c, t, Point::new(PAD - 2.0, 16.0), 36.0);
        let mut x = NUMBERS;
        for (digits, unit) in self.rates() {
            let end = left(c, x, 34.0, &digits, LARGE, t.fg);
            x = left(c, end + 5.0, 39.0, unit, UNIT, t.muted) + 14.0;
        }
        if all && self.shown.is_none() && let Some(ms) = self.frame_ms {
            right(c, far, 39.0, &format!("{ms:.1} ms"), LABEL, t.muted);
        }
        let mut y = 62.0;
        if self.graph() {
            self.frames(c, t, Rect::new(PAD, y + 4.0, r.width - 2.0 * PAD, 48.0));
            y += 58.0;
        }
        let entries = self.entries();
        if entries.is_empty() {
            return;
        }
        c.fill(Rect::new(PAD, y + 3.0, r.width - 2.0 * PAD, 1.0), t.line);
        y += 13.0;
        let mut before = entries[0].icon.is_some();
        for e in entries {
            if before && e.icon.is_none() {
                c.fill(Rect::new(PAD, y + 5.0, r.width - 2.0 * PAD, 1.0), t.line);
                y += 11.0;
            }
            before = e.icon.is_some();
            let middle = y + ROW / 2.0;
            let mut x = PAD;
            if let Some(icon) = e.icon {
                icons::page(c, icon, Rect::new(x, middle - 8.5, 17.0, 17.0), t.muted);
                x += 26.0;
            }
            left(c, x, middle, e.label, LABEL, t.muted);
            let colour = match e.heat {
                Heat::Fine => t.fg,
                Heat::Warm => t.warn,
                Heat::Bad => t.danger,
            };
            right(c, far, middle, &e.value, VALUE, colour);
            y += ROW;
        }
    }

    /// The last frames: high is slow; the faint line is thirty a second.
    fn frames(&self, c: &mut Canvas, t: &Theme, r: Rect) {
        const TOP: f32 = 70.0;
        let y = |ms: f32| r.bottom() - if ms.is_finite() { (ms / TOP).clamp(0.0, 1.0) } else { 1.0 } * r.height;
        c.fill(Rect::new(r.x, y(1000.0 / 30.0), r.width, 1.0), t.line_strong);
        let step = r.width / (self.last.len() - 1) as f32;
        let points: Vec<_> = self.last.iter().enumerate().map(|(i, &ms)| Point::new(r.x + i as f32 * step, y(ms))).collect();
        c.clipped(Rect::new(r.x - 2.0, r.y - 2.0, r.width + 4.0, r.height + 4.0), |c| c.line(&points, 1.5, t.accent));
    }
}

fn left(c: &mut Canvas, x: f32, y: f32, text: &str, style: TextStyle, colour: Rgb) -> f32 {
    x + c.text(Point::new(x, baseline(y, style)), text, style, colour)
}

fn right(c: &mut Canvas, x: f32, y: f32, text: &str, style: TextStyle, colour: Rgb) {
    left(c, x - measure(text, style), y, text, style, colour);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full(much: Much) -> Hud {
        Hud {
            much,
            fps: Some(37.2),
            shown: Some(74.0),
            frame_ms: Some(26.9),
            slow: Some([32.0, 48.0, 82.0]),
            last: (0..200).map(|i| 26.0 + (i % 7) as f32).collect(),
            card: Some(96.0),
            card_memory: Some([13 << 30, 14 << 30]),
            processor: Some([41.0, 61.0]),
            memory: Some([12 << 30, 9 << 30]),
            waiting: 3,
        }
    }

    #[test]
    fn it_grows_with_what_is_asked_and_the_line_does_not_move() {
        let [line, few, all] = [Much::Line, Much::Few, Much::All].map(|m| full(m).size());
        assert!(line.height < few.height && few.height < all.height && few.width < all.width);
        let mut hud = full(Much::Line);
        for fps in [None, Some(8.0), Some(144.0)] {
            hud.fps = fps;
            assert_eq!(hud.size(), line);
        }
        hud.shown = None;
        assert!(hud.size().width < line.width);
    }

    #[test]
    fn the_generated_rate_comes_first_and_both_fit() {
        let mut hud = full(Much::Few);
        assert_eq!(hud.words()[..2], ["74 FG", "37 FPS"]);
        (hud.fps, hud.shown) = (Some(120.0), Some(240.0));
        let took: f32 = hud.rates().iter().map(|(n, unit)| measure(n, LARGE) + 5.0 + measure(unit, UNIT) + 14.0).sum();
        for much in [Much::Few, Much::All] {
            hud.much = much;
            assert!(NUMBERS + took - 14.0 <= hud.size().width - PAD, "{much:?}: {took}");
        }
        hud.shown = None;
        assert_eq!(hud.words()[0], "120 FPS");
    }

    #[test]
    fn everything_fits_beside_its_name() {
        let mut hud = full(Much::All);
        (hud.card_memory, hud.memory) = (Some([113 << 30, 114 << 30]), Some([112 << 30, 109 << 30]));
        for much in [Much::Few, Much::All] {
            hud.much = much;
            let room = hud.size().width - 2.0 * PAD;
            for e in hud.entries() {
                let took = measure(e.label, LABEL) + measure(&e.value, VALUE) + if e.icon.is_some() { 26.0 } else { 0.0 };
                assert!(took + 6.0 <= room, "{}: {took} of {room}", e.label);
            }
        }
    }

    #[test]
    fn glass_goes_from_solid_to_nothing_but_the_letters() {
        for theme in [Theme::FLAMINGO, Theme::FLAMINGO_NIGHT] {
            for much in [Much::Line, Much::Few, Much::All] {
                for (clear, alpha) in [(0, 255), (50, 128), (100, 0)] {
                    let hud = full(much);
                    let p = hud.draw(&theme, 1.25, clear);
                    let ground = p.alpha.iter().filter(|&&a| a == alpha).count();
                    assert!(ground > p.alpha.len() / 4, "{much:?} {clear}: {ground} of {}", p.alpha.len());
                    // The letters stay, and on clear glass they are light.
                    let ink = if clear > 40 { Theme::FLAMINGO_NIGHT.fg } else { theme.fg };
                    assert!(p.pixels.iter().zip(&p.alpha).any(|(rgb, a)| *a == 255 && *rgb == ink.0), "{much:?} {clear}");
                    assert!(p.pixels.iter().zip(&p.alpha).all(|(rgb, a)| rgb.iter().all(|v| v <= a)), "{much:?} {clear}");
                }
            }
        }
    }

    #[test]
    fn nothing_known_and_nonsense_are_drawn_too() {
        for much in [Much::Line, Much::Few, Much::All] {
            Hud { much, ..Hud::default() }.draw(&Theme::FLAMINGO, 1.0, 100);
            let odd = Hud {
                much, fps: Some(f32::MAX), shown: Some(f32::NAN), frame_ms: Some(f32::INFINITY), last: vec![f32::NAN, -1.0, f32::MAX],
                slow: Some([0.0, f32::NAN, f32::MAX]), card_memory: Some([u64::MAX, 0]), ..Hud::default()
            };
            odd.draw(&Theme::FLAMINGO, 1.0, 30);
        }
    }
}
