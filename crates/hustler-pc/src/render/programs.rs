//! The pipelines of the engine's pipeline objects ([`super::pipelines`] has them by description).
//!
//! The engine draws with an object of its device's; what it described when it created the object was written down then
//! ([`super::device::described`]). An object's address is used again when it is gone, so the description decides: another one at the same address
//! is another pipeline.
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use super::ahead::{Drawn, Wanted};
use super::{collect, created};
use super::desc::Pipeline;
use super::fast::Map;
use super::parts;
use super::pipelines::{Made, Pipelines};
use super::rr::Behind;
use super::slow::{self, On};
use crate::system::window;

/// After so many turns what was drawn with in them is written down ([`Drawn::lately`]).
const LATELY: u32 = 120;

/// What the engine's object stands for.
pub(crate) struct Program {
    of: Pipeline,
    /// The engine's words for it.
    words: Arc<[u8]>,
    /// As drawn as a rule, and the form that leaves out pixels of each four ([`super::engine::quad_pixels`]).
    whole: Arc<Made>,
    quad: OnceLock<Arc<Made>>,
    pub(crate) samples: u32,
    pub(crate) sample_mask: u32,
    /// Things of the world, which the engine draws again in every frame ([`of_the_world`]).
    world: bool,
    /// A draw of the main picture's has waited for it, as a rule and with the quad mask, and it did not come in time.
    given_up: [AtomicBool; 2],
    /// What Ray Reconstruction wants of it.
    pub(crate) behind: Option<Behind>,
    /// What AMD's Ray Regeneration does behind it.
    pub(crate) regenerates: Option<super::regeneration::At>,
    /// And in front of it.
    pub(crate) soft: Option<super::regeneration::soft::Does>,
    /// In how many parts its dispatches run whose numbers of groups the card reads ([`super::parts`]).
    pub(super) parts: u32,
}

/// The words the engine described an object with.
pub(crate) type Describe = Box<dyn Fn(usize) -> Option<Arc<[u8]>> + Send + Sync>;

type Known = (Arc<[u8]>, Option<Arc<Program>>);

pub(crate) struct Programs {
    pub(crate) pipelines: Pipelines,
    describe: Describe,
    by_object: RwLock<Map<usize, Known>>,
    /// Draws wait this long for a pipeline that is not made yet; then they are left out.
    wait: Duration,
    /// The list of what is drawn with, for the next start.
    drawn: Option<Drawn>,
    pub(crate) counts: Counts,
    failed: Mutex<Vec<String>>,
}

#[derive(Default)]
pub(crate) struct Counts {
    objects: AtomicU64,
    /// Objects nobody described, or whose description says something new.
    unknown: AtomicU64,
    /// Draws and dispatches left out because their pipeline was not there yet, and because there never will be one.
    pub(crate) late: AtomicU64,
    pub(crate) without: AtomicU64,
    waited_us: AtomicU64,
    /// Draws of the main picture's that did not wait any longer, and pipelines begun when the engine created them.
    brief: AtomicU64,
    begun: AtomicU64,
}

/// How long a draw waits for its pipeline as a rule.
pub(super) const WAIT: Duration = Duration::from_secs(5);
/// And one of the main picture's: long enough for what comes from disk. What has to be compiled takes up to a second and more, and the whole game would
/// stand still for one thing that has just come into sight. It is drawn some frames later instead.
const BRIEF: Duration = Duration::from_millis(8);

/// Whether a pipeline draws the world's things into the passes that begin anew with every frame: a mesh program, the main depth's format, and the targets
/// of surfaces (two kinds of them), of what lies on them, of what one sees through, or none (depth alone). What the engine draws once and keeps (atlases,
/// distant things' pictures, shadows) has other formats.
fn of_the_world(of: &Pipeline) -> bool {
    let Some(g) = &of.graphics else { return false };
    let formats: Vec<i32> = g.targets.RTFormats.iter().take(g.targets.NumRenderTargets as usize).map(|f| f.0).collect();
    draws_things(of.mesh.is_some(), g.depth_format.0, &formats)
}

fn draws_things(mesh: bool, depth: i32, targets: &[i32]) -> bool {
    const TARGETS: [&[i32]; 6] = [&[29, 28, 28, 28, 34, 28], &[29, 28, 28, 28, 28, 28], &[29, 28, 34], &[41, 61, 61], &[10], &[]];
    mesh && depth == 20 && TARGETS.contains(&targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_drawn_anew_with_every_frame_may_be_left_out() {
        for targets in [&[29, 28, 28, 28, 34, 28][..], &[29, 28, 34], &[41, 61, 61], &[10], &[]] {
            assert!(draws_things(true, 20, targets) && !draws_things(false, 20, targets) && !draws_things(true, 55, targets), "{targets:?}");
        }
        // An atlas, a picture of something distant, the screen: drawn once and kept, or with nothing to come after it.
        for targets in [&[29][..], &[87, 87], &[28]] {
            assert!(!draws_things(true, 20, targets), "{targets:?}");
        }
        assert!(BRIEF * 4 < WAIT && BRIEF >= Duration::from_millis(5), "what is on disk takes a few milliseconds");
    }

    #[test]
    fn only_the_windows_far_away_wait_for_their_culling() {
        let of = |vertex, mesh, pixel, compute| far_windows(&Pipeline { compute, mesh, vertex, pixel, graphics: None });
        assert!(of(Some(1), None, Some(FAR_WINDOWS), None) && of(None, Some(1), Some(FAR_WINDOWS), None));
        assert!(!of(Some(FAR_WINDOWS), None, Some(1), None) && !of(Some(1), None, None, None) && !of(None, None, None, Some(FAR_WINDOWS)));
    }
}

/// PS_DistantWindowEmissivesDeferred.
const FAR_WINDOWS: u64 = 0xa09d_cf11_2c93_45a7;

fn far_windows(of: &Pipeline) -> bool {
    of.pixel == Some(FAR_WINDOWS)
}

impl Program {
    /// Whether it is the compute program of this hash.
    #[inline]
    pub(crate) fn computes(&self, hash: u64) -> bool {
        self.of.compute == Some(hash)
    }

    /// Whether it draws the lit windows of buildings far away.
    #[inline]
    pub(crate) fn draws_far_windows(&self) -> bool {
        far_windows(&self.of)
    }

    /// Its programs' hashes, for people.
    pub(crate) fn names(&self) -> String {
        let of = &self.of;
        let mut names: Vec<String> = Vec::new();
        for (stage, hash) in [("cs", of.compute), ("ms", of.mesh), ("vs", of.vertex), ("ps", of.pixel)] {
            names.extend(hash.map(|h| format!("{stage}={h:016x}")));
        }
        names.join(" ")
    }

}

impl Programs {
    pub(crate) fn new(pipelines: Pipelines, describe: Describe, wait: Duration) -> Programs {
        Programs { pipelines, describe, by_object: RwLock::default(), wait, drawn: None, counts: Counts::default(), failed: Mutex::default() }
    }

    /// Writes down from now on what is drawn with.
    pub(crate) fn noted_in(self, drawn: Option<Drawn>) -> Programs {
        Programs { drawn, ..self }
    }

    /// Makes what was drawn with in earlier runs, the first of `before` first, and leaves room for what is new. (Behind what a draw waits for.) Returns
    /// those that have to wait for one of Fidelity's programs: [`Self::later`].
    pub(crate) fn ahead<'a>(&self, before: &'a [Wanted]) -> Vec<&'a Wanted> {
        let (wait, now): (Vec<_>, Vec<_>) = before.iter().take(self.pipelines.most() * 3 / 4).partition(|(of, _)| self.pipelines.awaits(of));
        now.into_iter().for_each(|(of, quad)| drop(self.pipelines.prepare(of, *quad)));
        wait
    }

    /// Makes those too, as their programs come, for as long as `most`: some the engine may not make in this run at all.
    pub(crate) fn later(&self, mut wait: Vec<&Wanted>, most: Duration) {
        let began = Instant::now();
        while !wait.is_empty() && began.elapsed() < most {
            std::thread::sleep(Duration::from_millis(500));
            wait.retain(|(of, quad)| {
                let waits = self.pipelines.awaits(of);
                if !waits {
                    drop(self.pipelines.prepare(of, *quad));
                }
                waits
            });
        }
    }

    /// Has the driver compile what is in this PC's own list ([`super::met`]) and not kept yet: some pipelines more after each run. How many that were.
    pub(crate) fn keep(&self, list: &Path) -> usize {
        let all = created::pipelines(list).unwrap_or_default();
        all.iter().filter(|of| self.pipelines.keep(of, false) == Ok(true)).count()
    }

    /// A turn of the pipelines is over ([`Pipelines::turn`]). Now and then it is written down what was drawn with lately.
    ///
    /// # Safety
    /// As there.
    pub(crate) unsafe fn turn(&self, through: &dyn Fn(Instant) -> bool) {
        // SAFETY: the caller's.
        let now = unsafe { self.pipelines.turn(through) };
        if now.is_multiple_of(LATELY)
            && let Some(d) = &self.drawn
        {
            d.lately(&self.pipelines.wanted_since(now - LATELY));
        }
    }

    /// The engine has created one while it runs that no list had: it is made at once, behind what draws wait for.
    pub(crate) fn created(&self, words: &[u8]) {
        if let Ok(of) = created::pipeline(words)
            && !self.pipelines.awaits(&of)
        {
            drop(self.pipelines.prepare(&of, false));
            if let Some(small) = super::ahead::small(&of) {
                drop(self.pipelines.prepare(&small, false));
            }
            self.counts.begun.fetch_add(1, Relaxed);
        }
    }

    fn note(&self, of: &Pipeline, quad: bool, words: &[u8]) {
        if let Some(d) = &self.drawn {
            d.note(of, quad, words);
        }
    }

    /// What an API object of the engine's draws with. `None`: nobody knows it.
    pub(crate) fn of(&self, object: usize) -> Option<Arc<Program>> {
        let words = (self.describe)(object)?;
        if let Some((w, p)) = self.by_object.read().unwrap_or_else(|e| e.into_inner()).get(&object)
            && Arc::ptr_eq(w, &words)
        {
            return p.clone();
        }
        let program = match created::pipeline(&words) {
            Ok(of) => {
                let whole = self.pipelines.get(&of, false);
                self.note(&of, false, &words);
                let (samples, sample_mask) = of.graphics.as_ref().map_or((1, 1), |g| (g.samples.Count.max(1), g.sample_mask));
                self.counts.objects.fetch_add(1, Relaxed);
                let world = of_the_world(&of);
                let behind = Behind::of(of.compute, of.pixel);
                let regenerates = super::regeneration::At::of(of.compute);
                let soft = super::regeneration::soft::Does::of(of.compute);
                // (Without Ray Reconstruction it is as it always was.)
                let output = crate::settings::output().map(|(w, h)| [w, h]);
                let parts = if super::rr::on() { parts::of(of.compute, output) } else { 1 };
                Some(Arc::new(Program { of, words: words.clone(), whole, quad: OnceLock::new(), samples, sample_mask, world, given_up: Default::default(), behind, regenerates, soft, parts }))
            }
            Err(why) => {
                self.counts.unknown.fetch_add(1, Relaxed);
                self.say(&format!("a pipeline's description: {why}"));
                None
            }
        };
        self.by_object.write().unwrap_or_else(|e| e.into_inner()).insert(object, (words, program.clone()));
        program
    }

    /// The pipeline to draw with now. `None`: not yet, or never (counted). `main`: into the picture itself, which begins anew with every frame.
    pub(crate) fn ready<'a>(&self, p: &'a Program, quad: bool, main: bool) -> Option<&'a Arc<Made>> {
        let with_mask = || {
            self.note(&p.of, true, &p.words);
            self.pipelines.get(&p.of, true)
        };
        let made = if quad { p.quad.get_or_init(with_mask) } else { &p.whole };
        let made = made.instead().unwrap_or(made);
        if self.pipelines.want(made) {
            return Some(made);
        }
        if let Some(why) = made.failed() {
            self.counts.without.fetch_add(1, Relaxed);
            self.say(why);
            return None;
        }
        // (It may only have been asked for ahead of its time, or its state went because nobody wanted it for long: now it is wanted.)
        let _ = self.pipelines.get(&p.of, quad);
        let began = Instant::now();
        let brief = main && p.world && self.wait == WAIT;
        let given_up = &p.given_up[usize::from(quad)];
        // (Once for each: many draws have the same one, and the next frames' come again.)
        let there = if brief { !given_up.load(Relaxed) && made.wait(BRIEF).is_some() } else { self.comes(made) };
        if brief && !there && made.failed().is_none() {
            given_up.store(true, Relaxed);
            self.counts.brief.fetch_add(1, Relaxed);
        }
        self.counts.waited_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
        slow::spent(On::Programs, began.elapsed());
        // (The card may just have refused it with a program of Fidelity's.)
        if !there && let Some(other) = made.instead().filter(|other| self.pipelines.want(other)) {
            return Some(other);
        }
        if !there {
            self.counts.late.fetch_add(1, Relaxed);
        }
        there.then_some(made)
    }

    /// Whether it is there within the time a draw waits. The engine takes a frame of half a minute for the end of all things, and the first one of the world
    /// may well wait that long for its pipelines, one after the other: meanwhile it is told that somebody works.
    fn comes(&self, made: &Made) -> bool {
        const SAYS_SO: Duration = Duration::from_secs(1);
        let mut left = if collect::all_is_named() { Duration::ZERO } else { self.wait };
        while !left.is_zero() {
            window::goes_on();
            let (began, time) = (Instant::now(), left.min(SAYS_SO));
            if made.wait(time).is_some() {
                return true;
            }
            // (Sooner than that: there will be none.)
            if began.elapsed() < time {
                return false;
            }
            left -= time;
        }
        false
    }

    fn say(&self, why: &str) {
        let mut f = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        if f.len() < 40 && !f.iter().any(|w| w == why) {
            tracing::warn!(why, "PC renderer: a pipeline that will not draw");
            f.push(why.to_owned());
        }
    }

    pub(crate) fn waiting(&self) -> u64 {
        self.pipelines.stats().waiting
    }

    pub(crate) fn line(&self) -> String {
        let (c, s) = (&self.counts, self.pipelines.stats());
        let n = |v: &AtomicU64| v.load(Relaxed);
        format!(
            "pipelines: {} objects of the engine's ({} not understood), {} made in {:.0} ms of threads (longest {:.0} ms), {} of them from disk in {:.0} ms, {} gone again and {} of those wanted once more ({} \
             may stay), {} waiting, {} failed; \
             {} draws left out until theirs is there, {} for good, {} of the picture's waited a moment only, {} begun when the engine created them; waited {} ms; {} root signatures; {}; {} drawn with so far, in all runs",
            n(&c.objects),
            n(&c.unknown),
            s.made,
            s.milliseconds,
            s.longest_milliseconds,
            s.from_disk,
            s.from_disk_milliseconds,
            s.gone,
            s.again,
            self.pipelines.most(),
            s.waiting,
            s.failed,
            n(&c.late),
            n(&c.without),
            n(&c.brief),
            n(&c.begun),
            n(&c.waited_us) / 1000,
            s.signatures,
            self.pipelines.kept(),
            self.drawn.as_ref().map_or(0, Drawn::len)
        )
    }
}
