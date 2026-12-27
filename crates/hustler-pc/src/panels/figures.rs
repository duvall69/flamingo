//! How the game runs, in a corner of the picture: how long its frames take, and what they cost the PC.
use larp_overlay::Hud;
use larp_overlay::hud::Much;

use super::page::*;

/// The numbers. Whatever is not known has no line.
#[derive(Clone, Default, Debug)]
pub(super) struct Figures {
    /// How long a frame took on average in the last second (milliseconds, as all of them here).
    pub(super) frame: Option<f32>,
    /// So many frames the screen gets for one of the engine's, where the card generates some between them.
    pub(super) shown: Option<f32>,
    /// ... on average the slowest hundredth of the frames of the last minute, the slowest thousandth, and the longest.
    pub(super) slow: Option<[f32; 3]>,
    /// The last frames, one after the other.
    pub(super) last: Vec<f32>,
    /// How busy the graphics card is (percent), and its memory: what the game has of it, and what it may have.
    pub(super) card: Option<f32>,
    pub(super) card_memory: Option<[u64; 2]>,
    /// How busy the processor is: with the game, with everything.
    pub(super) processor: Option<[f32; 2]>,
    /// Ordinary memory: what the game has, and what is free.
    pub(super) memory: Option<[u64; 2]>,
    /// Pipelines that are being made.
    pub(super) waiting: u64,
}

/// What holds the game up: which kind of thing, and the words for it.
pub(super) type Found = (u8, String);

/// One line of it.
pub(super) fn said(what: &str) -> Page {
    const HEIGHT: f32 = 1.3;
    let wide = what.chars().count() as f32 * 0.56 + 1.0;
    let mut p = Page::wide(wide);
    let y = p.more(HEIGHT);
    p.words([0.5, y], [wide - 0.5, HEIGHT], what, How::of(WARN));
    p
}

/// Columns of the graph.
const COLUMNS: usize = 200;

impl Figures {
    /// What the times of the last minute's frames say, the oldest first.
    pub(super) fn of_frames(times: &[f32]) -> Figures {
        let mut second = 0.0;
        let recent = times.iter().rev().take_while(|&&t| {
            let within = second < 1000.0;
            second += t;
            within
        });
        let recent: Vec<_> = recent.copied().collect();
        let mean = |of: &[f32]| of.iter().sum::<f32>() / of.len() as f32;
        let mut sorted = times.to_vec();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let slowest = |part: usize| mean(&sorted[..sorted.len().div_ceil(part)]);
        Figures {
            frame: (!recent.is_empty()).then(|| mean(&recent)),
            slow: (!sorted.is_empty()).then(|| [slowest(100), slowest(1000), sorted[0]]),
            last: times[times.len().saturating_sub(COLUMNS)..].to_vec(),
            ..Figures::default()
        }
    }

    /// What the player should know of; with `always`, also what sets the pace if nothing is wrong.
    pub(super) fn holds_up(&self, always: bool) -> Option<Found> {
        // (One or two are nothing: they are made behind the game's back.)
        if self.waiting >= 8 {
            return Some((0, format!("Making shaders: {} to go", self.waiting)));
        }
        if let Some([has, may]) = self.card_memory.filter(|[has, may]| *has as f64 > 0.97 * *may as f64) {
            return Some((1, format!("Card memory is full: {} of {}", gigabytes(has), gigabytes(may))));
        }
        if let Some([_, free]) = self.memory.filter(|m| m[1] < 1 << 30) {
            return Some((2, format!("Little memory left: {}", gigabytes(free))));
        }
        let busy = self.card.filter(|_| always)?;
        Some(if busy >= 95.0 { (3, "The graphics card sets the pace".into()) } else { (4, "The processor or the frame limit sets the pace".into()) })
    }

    /// Frames a second on the screen, where some of them are generated.
    fn on_the_screen(&self) -> Option<f32> {
        Some(1000.0 / self.frame.filter(|&ms| ms > 0.0)? * self.shown?)
    }

    /// ... as the panel shows them.
    pub(super) fn hud(&self, much: Much) -> Hud {
        let own = self.frame.filter(|&ms| ms > 0.0).map(|ms| 1000.0 / ms);
        Hud {
            much,
            fps: own,
            shown: self.on_the_screen(),
            frame_ms: self.frame,
            slow: self.slow,
            last: self.last.clone(),
            card: self.card,
            card_memory: self.card_memory,
            processor: self.processor,
            memory: self.memory,
            waiting: self.waiting,
        }
    }
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / f64::from(1 << 30))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_holds_the_game_up_is_said() {
        let calm = Figures { card: Some(99.0), card_memory: Some([9 << 30, 14 << 30]), memory: Some([20 << 30, 6 << 30]), waiting: 3, ..Figures::default() };
        let kind = |f: &Figures, always| f.holds_up(always).map(|found| found.0);
        assert_eq!((kind(&calm, false), kind(&calm, true)), (None, Some(3)));
        assert_eq!(kind(&Figures { waiting: 40, ..calm.clone() }, false), Some(0));
        assert_eq!(kind(&Figures { card_memory: Some([14 << 30, 14 << 30]), ..calm.clone() }, false), Some(1));
        assert_eq!(kind(&Figures { memory: Some([20 << 30, 1 << 29]), ..calm }, false), Some(2));
    }

    #[test]
    fn the_last_second_and_the_slowest_frames_of_a_minute() {
        // A minute of sixty a second, of which three frames are late, then a second of a hundred.
        let mut times = vec![1000.0 / 60.0; 3600];
        (times[7], times[900], times[1800]) = (300.0, 60.0, 90.0);
        times.extend([10.0; 100]);
        let f = Figures::of_frames(&times);
        assert_eq!(f.frame, Some(10.0));
        let [hundredth, thousandth, longest] = f.slow.unwrap();
        // Thirty-seven of 3700, and four.
        let usual = 1000.0 / 60.0;
        assert!((hundredth - (450.0 + 34.0 * usual) / 37.0).abs() < 1e-2, "{hundredth}");
        assert!((thousandth - (450.0 + usual) / 4.0).abs() < 1e-2, "{thousandth}");
        assert_eq!((longest, f.last.len()), (300.0, COLUMNS));
        // One frame longer than a second is the last second's; and before the first there is nothing.
        assert_eq!(Figures::of_frames(&[5.0, 2000.0]).frame, Some(2000.0));
        let none = Figures::of_frames(&[]);
        assert!(none.frame.is_none() && none.slow.is_none() && none.last.is_empty());
    }

    #[test]
    fn the_panel_says_what_is_known_and_no_more() {
        let mut f = Figures::of_frames(&[25.0; 100]);
        assert_eq!(f.hud(Much::Few).words(), ["40 FPS", "Frame: 25.0 ms", "Slowest 1%: 40 FPS"]);
        f.shown = Some(3.0);
        assert_eq!(f.hud(Much::Line).words(), ["120 FG", "40 FPS"]);
        f.card = Some(97.4);
        f.card_memory = Some([11 << 30, 10 << 30]);
        f.processor = Some([41.6, 55.0]);
        f.memory = Some([13 << 30, 512 << 20]);
        f.waiting = 12;
        let all = f.hud(Much::All).words().join("|");
        for said in ["Graphics card: 97%", "Card memory: 11.0 of 10.0 GB", "Processor: game 42%, all 55%", "Memory: 13.0 GB, 0.5 GB free", "Making shaders: 12"] {
            assert!(all.contains(said), "{said}: {all}");
        }
        // Without a frame there are no numbers, and nothing is divided by nought.
        assert_eq!(Figures::default().hud(Much::Few).words(), ["- FPS"]);
    }
}
