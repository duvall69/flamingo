//! The program's bird and the pages' line icons, each in a square of its own.

use crate::canvas::Canvas;
use crate::geometry::{Point, Rect};
use crate::theme::{Rgb, Theme};

/// The outline that an SVG path (absolute M, L, C, H, V and Z) goes along, `size` wide where the path has `view`.
fn outline(path: &str, at: Point, size: f32, view: f32) -> Vec<Vec<Point>> {
    const STEPS: usize = 10;
    let scale = size / view;
    let place = |x: f32, y: f32| Point::new(at.x + x * scale, at.y + y * scale);
    let mut lines: Vec<Vec<Point>> = Vec::new();
    let mut pen = (0.0, 0.0);
    let mut numbers: Vec<f32> = Vec::new();
    let mut command = 'M';
    let mut word = String::new();
    let mut take = |command: char, numbers: &mut Vec<f32>, lines: &mut Vec<Vec<Point>>| {
        let need = match command {
            'C' => 6,
            'H' | 'V' => 1,
            _ => 2,
        };
        if numbers.len() < need {
            return;
        }
        let n = std::mem::take(numbers);
        match command {
            'M' => lines.push(vec![place(n[0], n[1])]),
            'C' => {
                let curve = |t: f32, a: f32, b: f32, c: f32, d: f32| {
                    let u = 1.0 - t;
                    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                };
                let line = lines.last_mut().expect("a path begins with M");
                for i in 1..=STEPS {
                    let t = i as f32 / STEPS as f32;
                    line.push(place(curve(t, pen.0, n[0], n[2], n[4]), curve(t, pen.1, n[1], n[3], n[5])));
                }
            }
            _ => {
                let to = match command {
                    'H' => (n[0], pen.1),
                    'V' => (pen.0, n[0]),
                    _ => (n[0], n[1]),
                };
                lines.last_mut().expect("a path begins with M").push(place(to.0, to.1));
            }
        }
        pen = match command {
            'C' => (n[4], n[5]),
            'H' => (n[0], pen.1),
            'V' => (pen.0, n[0]),
            _ => (n[0], n[1]),
        };
    };
    for c in path.chars().chain([' ']) {
        if c.is_ascii_digit() || c == '.' || c == '-' {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            numbers.push(word.parse().unwrap_or_default());
            word.clear();
            take(command, &mut numbers, &mut lines);
        }
        if c.is_ascii_uppercase() {
            if c == 'Z' {
                if let Some(line) = lines.last_mut() {
                    line.push(line[0]);
                }
            } else {
                command = c;
            }
        }
    }
    lines
}

// The launcher's `public/brand/flamingo.svg` has the same paths.
const BODY: &str = "M33 60C31.5 51 38 44.5 48 43.5C60 42.3 70 48 87 42.5C86 58 74.5 72.5 56 72.5C43 72.5 34.5 68.5 33 60Z";
const NECK: &str = "M36 15.3C42 12.2 50 13 53.5 19C58.5 27 53 35.5 47.5 42C44.5 45.8 43.6 49 44.5 53L33 60C30.5 50 33.5 43 39 36.5C43.5 31 47.5 26.5 45.3 22.7C43.6 19.8 40.5 20.8 39 23.3C37.3 26 34 27.5 31 26Z";
const BEAK: &str = "M39 14.6C30 14.8 21.3 22 23 34.5C26.5 33 29.5 29 35 26.8Z";
const TIP: &str = "M22.6 29.5C22.3 31 22.4 32.7 23 34.5C25 33.6 26.5 32.1 28.1 30.3C26 30.8 24.2 30.6 22.6 29.5Z";
const WING: &str = "M50 54.5C60 51.5 69 54 79.5 51C74 60.5 64 65.5 53.5 63.5C48.5 62.5 46 57 50 54.5Z";
const LEGS: &str = "M56.5 70.5V93M56.5 93H49M61 70L69.5 78.5L57 83.5";

/// The flamingo before the sun that goes down, in a square `size` wide. Its colours are its own on every theme.
pub fn flamingo(canvas: &mut Canvas, theme: &Theme, at: Point, size: f32) {
    if !size.is_finite() || size <= 0.0 {
        return;
    }
    const HIGH: Rgb = Rgb::hex(0xffc48f);
    const LOW: Rgb = Rgb::hex(0xf58c8c);
    const PINK: Rgb = Rgb::hex(0xd1587a);
    const LEG: Rgb = Rgb::hex(0xb84a6b);
    const PALE: Rgb = Rgb::hex(0xf0a0a6);
    let one = size / 100.0;
    // The sun: from light to pink, and in stripes where it meets the water. (Those are nothing where it is small.)
    let stripes: &[(f32, f32)] = if size >= 24.0 { &[(10.0, 61.5), (64.5, 70.5), (73.5, 78.5), (81.5, 84.0)] } else { &[(10.0, 84.0)] };
    for &(from, to) in stripes {
        let mut y = from;
        while y < to {
            let next = (y + 6.0).min(to);
            let band = Rect::new(at.x, at.y + y * one, size, (next - y) * one);
            canvas.clipped(band, |c| c.circle(Point::new(at.x + 58.0 * one, at.y + 47.0 * one), 37.0 * one, HIGH.mix(LOW, (y - 10.0) / 74.0)));
            y = next;
        }
    }
    for line in outline(LEGS, at, size, 100.0) {
        canvas.line(&line, 3.2 * one, LEG);
    }
    // (On a dark ground the beak's end would be gone.)
    let tip = Rgb::hex(0x3b2433).mix(theme.fg, if theme.dark() { 0.35 } else { 0.0 });
    for (path, colour) in [(BODY, PINK), (NECK, PINK), (BEAK, PINK), (TIP, tip), (WING, PALE)] {
        for shape in outline(path, at, size, 100.0) {
            canvas.polygon(&shape, colour);
        }
    }
}

/// A page's picture in lines, by the page's name.
pub fn page(canvas: &mut Canvas, name: &str, rect: Rect, colour: Rgb) {
    let path = match name {
        "Ray tracing" => "M8 12C8 6.7 16 6.7 16 12C16 17.3 8 17.3 8 12ZM12 2V5M12 19V22M2 12H5M19 12H22M5 5L7 7M17 17L19 19M19 5L17 7M7 17L5 19",
        "Smoothness" => "M4 18C0 8 7 4.500 12 4.500C17 4.500 24 8 20 18M12 14L16 9",
        "Detail" => "M12 3L21 8L12 13L3 8ZM3 12L12 17L21 12M3 16L12 21L21 16",
        "Effects" => "M12 2C12.6 8.5 15.5 11.4 22 12C15.5 12.6 12.6 15.5 12 22C11.4 15.5 8.5 12.6 2 12C8.5 11.4 11.4 8.5 12 2Z",
        "Image" => "M3 5H21V19H3ZM3 16L8 11L13 16M12 15L15 12L21 17",
        "Screen" => "M3 4H21V16H3ZM12 16V20M8 20H16",
        "Controls" => "M8 3H16C18 3 18 5 18 7V16C18 23 6 23 6 16V7C6 5 6 3 8 3ZM12 7V10",
        "Key bindings" => "M2 6H22V18H2ZM6 10H6.1M10 10H10.1M14 10H14.1M18 10H18.1M7 14H17",
        "Controller" => "M7 7H17C21 7 22 18 20 18C18 18 17 15 16 15H8C7 15 6 18 4 18C2 18 3 7 7 7ZM8 9V13M6 11H10M16 11H16.1",
        "processor" => "M6 6H18V18H6ZM10 10H14V14H10ZM9 3V6M15 3V6M9 18V21M15 18V21M3 9H6M3 15H6M18 9H21M18 15H21",
        "memory" => "M3 7H21V16H3ZM7 10V13M12 10V13M17 10V13M6 16V19M12 16V19M18 16V19",
        _ => "M4 7H12M18 7H20M4 17H6M12 17H20M12 4.500V9.500H16V4.500ZM7 14.500V19.500H11V14.500Z",
    };
    for line in outline(path, Point::new(rect.x, rect.y), rect.width, 24.0) {
        canvas.line(&line, 1.6 * rect.width / 24.0, colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Size;

    #[test]
    fn a_path_goes_where_it_says_and_the_bird_stays_in_its_square() {
        let lines = outline("M2 4H10V8L2 8ZM1 1L3 3", Point::new(10.0, 0.0), 24.0, 12.0);
        let first: Vec<_> = lines[0].iter().map(|p| (p.x, p.y)).collect();
        assert_eq!(first, [(14.0, 8.0), (30.0, 8.0), (30.0, 16.0), (14.0, 16.0), (14.0, 8.0)]);
        assert_eq!(lines.len(), 2);
        for path in [BODY, NECK, BEAK, TIP, WING, LEGS] {
            for p in outline(path, Point::new(0.0, 0.0), 1.0, 100.0).concat() {
                assert!((0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y), "{path}");
            }
        }
        for theme in [Theme::FLAMINGO, Theme::FLAMINGO_NIGHT] {
            let mut canvas = Canvas::new(Size::new(40.0, 40.0), 1.0, theme.bg);
            flamingo(&mut canvas, &theme, Point::new(0.0, 0.0), 40.0);
            let picture = canvas.finish(0.0);
            assert!(picture.pixels.iter().filter(|p| **p != theme.bg.0).count() > 300);
        }
    }
}
