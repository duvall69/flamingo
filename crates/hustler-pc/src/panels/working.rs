//! Whether what the player is at does something at this moment, for the foot of the menu. (VODKA's menu says it too.) What does work a frame has a
//! count of it: that has to rise from one look to the next.
use std::time::{Duration, Instant};

use crate::engine::upscaler::{self as engines, Who};
use crate::engine::{lens_flares, rain, reflections};
use crate::render::{fsrfg, regeneration};
use crate::upscaler;

/// What there is to say of an option.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Says {
    /// Work is counted: how much there was so far, and what it is.
    Counts(u64, String),
    /// This is how it is.
    Is(String),
    /// It cannot work, and why.
    Cannot(String),
}

/// Work that stopped for so long is said not to be there.
const RESTS: Duration = Duration::from_millis(1500);

/// The option that was looked at last.
#[derive(Default)]
pub(super) struct Look {
    key: &'static str,
    count: u64,
    /// When it began to be looked at, and when the count rose last.
    began: Option<Instant>,
    rose: Option<Instant>,
}

impl Look {
    /// What to say, and whether something is wrong.
    pub(super) fn at(&mut self, key: &'static str, says: Option<Says>, now: Instant) -> Option<(String, bool)> {
        let (count, what) = match says? {
            Says::Is(text) => return Some((text, false)),
            Says::Cannot(why) => return Some((format!("Not working: {why}"), true)),
            Says::Counts(count, what) => (count, what),
        };
        if self.key != key || self.began.is_none() {
            *self = Look { key, count, began: Some(now), rose: None };
        } else if self.count != count {
            (self.count, self.rose) = (count, Some(now));
        }
        let since = self.rose.or(self.began).unwrap_or(now);
        Some(match self.rose {
            _ if now - since >= RESTS => ("On, but nothing for it to do at this moment.".into(), false),
            Some(_) => (format!("Working now: {what}"), false),
            None => ("Looking whether it works...".into(), false),
        })
    }
}

fn picture() -> Says {
    let who = engines::now();
    let (count, [w, h], [to_w, to_h], gave_up) = upscaler::so_far();
    let wanted = engines::wanted();
    match who {
        _ if gave_up => Says::Cannot("too many pictures failed, the game does it itself.".into()),
        Who::Engine if wanted != Who::Engine => Says::Cannot(format!("{} is not there, the game does it itself.", wanted.name())),
        Who::Engine => Says::Is("The game's own upscaler is in use.".into()),
        _ => Says::Counts(count, format!("{}, {w}x{h} to {to_w}x{to_h}.", who.name())),
    }
}

/// AMD's cleaning of what rays lit: all of it, or one part.
fn cleaned(part: Option<usize>) -> Option<Says> {
    const PARTS: [&str; 4] = ["reflections", "water", "distant shadows", "indirect light"];
    if engines::wanted() != Who::Fsr {
        return part.map(|_| Says::Cannot("it needs FSR as the upscaler.".into()));
    }
    if !regeneration::on() {
        return Some(Says::Cannot("Ray Reconstruction is off, or not there.".into()));
    }
    let all = regeneration::so_far();
    let said = |n: usize| all[n].1.map_or_else(|| PARTS[n].to_owned(), |ms| format!("{} {ms:.1} ms", PARTS[n]));
    Some(match part {
        Some(n) => Says::Counts(all[n].0, format!("{}.", said(n))),
        None => {
            let there: Vec<_> = (0..4).filter(|&n| all[n].0 != 0).map(said).collect();
            Says::Counts(all.iter().map(|a| a.0).sum(), format!("{}.", there.join(", ")))
        }
    })
}

/// What the engine knows of an option. `on`: whether it is chosen to do something.
pub(super) fn of(key: &str, on: bool) -> Option<Says> {
    match key {
        "upscaler" | "upscaler_mode" | "render_scale" => return Some(picture()),
        "full_reflections" => {
            return reflections::shift().map(|shift| Says::Is(if shift == 0 { "Now: a ray for every pixel." } else { "Now: a ray for every four pixels." }.into()));
        }
        _ if !on => return None,
        _ => {}
    }
    let hooked = |there: bool| if there { Says::Is("In place: the game's value is changed in every frame.".into()) } else { Says::Cannot("this version of the game is not known.".into()) };
    match key {
        "ray_reconstruction" => cleaned(None),
        "ray_regeneration_quality" => cleaned(None),
        "ray_regeneration_reflections" => cleaned(Some(0)),
        "ray_regeneration_water" => cleaned(Some(1)),
        "ray_regeneration_shadows" => cleaned(Some(2)),
        "ray_regeneration_light" => cleaned(Some(3)),
        "frame_generation" | "frame_generator" => fsrfg::so_far().map(|made| match made {
            Some(made) => Says::Counts(made, "FSR makes pictures between the game's.".into()),
            None => Says::Cannot("the graphics card's driver refused it.".into()),
        }),
        "lens_flares" => Some(hooked(lens_flares::there())),
        "rain_fix" => Some(if rain::there() { Says::Is("In place: free-roam rain is watched over.".into()) } else { Says::Cannot("this version of the game is not known.".into()) }),
        _ => None,
    }
}

/// The two that do something when they are off.
pub(super) fn of_what_is_left_out(key: &str, on: bool) -> Option<Says> {
    matches!(key, "film_grain" | "chromatic_aberration").then_some(())?;
    Some(match (on, lens_flares::there()) {
        (true, _) => Says::Is("As the game asks for it.".into()),
        (false, true) => Says::Is("In place: left out of every frame.".into()),
        (false, false) => Says::Cannot("this version of the game is not known.".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_is_there_while_its_count_rises() {
        let (mut look, t) = (Look::default(), Instant::now());
        let after = |ms| t + Duration::from_millis(ms);
        let counts = |n| Some(Says::Counts(n, "FSR.".into()));
        let mut says = |key, what, at| look.at(key, what, at).map(|(text, wrong)| (text.split(':').next().unwrap_or_default().to_owned(), wrong));
        let is = |text: &str, wrong| Some((text.to_owned(), wrong));
        assert_eq!(says("a", counts(5), t), is("Looking whether it works...", false));
        assert_eq!(says("a", counts(9), after(500)), is("Working now", false));
        assert_eq!(says("a", counts(9), after(1000)), is("Working now", false));
        assert_eq!(says("a", counts(9), after(2100)), is("On, but nothing for it to do at this moment.", false));
        assert_eq!(says("a", counts(10), after(2600)), is("Working now", false));
        // Another one begins anew.
        assert_eq!(says("b", counts(70), after(3000)), is("Looking whether it works...", false));
        assert_eq!(says("b", counts(70), after(4600)), is("On, but nothing for it to do at this moment.", false));
        assert_eq!(says("c", Some(Says::Cannot("x".into())), after(5000)), is("Not working", true));
        assert_eq!(says("c", None, after(5000)), None);
    }

    #[test]
    fn what_is_off_says_nothing() {
        for key in ["ray_reconstruction", "ray_regeneration_water", "frame_generation", "lens_flares", "rain_fix", "vignette"] {
            assert_eq!(of(key, false), None, "{key}");
        }
        assert_eq!(of_what_is_left_out("vignette", false), None);
        assert_eq!(of_what_is_left_out("film_grain", true), Some(Says::Is("As the game asks for it.".into())));
    }
}
