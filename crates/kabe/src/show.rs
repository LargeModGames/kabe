//! The wallpapers of a run: what each monitor draws.

// Only a backend uses the show of a run.
#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use std::num::NonZeroU32;
use std::path::PathBuf;

use kabe::settings::Values;
use kabe::surface::Target;
use kabe::wallpaper::Wallpaper;

use crate::args::Plan;

/// What one monitor draws when it differs from the main wallpaper.
struct Own {
    monitor: String,
    wallpaper: Option<Wallpaper>,
    fps: Option<NonZeroU32>,
}

/// What a run draws: the main wallpaper, and what single monitors draw in its place.
pub struct Show {
    main: Wallpaper,
    fps: NonZeroU32,
    own: Vec<Own>,
    /// The values that the settings give to wallpapers.
    values: Values,
}

/// Reads a wallpaper and prints what the settings give it and it cannot take.
fn load(path: PathBuf, values: &Values) -> Result<Wallpaper, String> {
    let wallpaper = Wallpaper::load(path, values)?;
    for note in wallpaper.notes() {
        eprintln!("kabe: {note}");
    }
    Ok(wallpaper)
}

impl Show {
    /// Reads each wallpaper of `plan`.
    pub fn load(plan: Plan) -> Result<Self, String> {
        let values = plan.values;
        let own = plan.monitors.into_iter().map(|(monitor, settings)| {
            Ok(Own {
                monitor,
                wallpaper: settings
                    .shader
                    .map(|path| load(path, &values))
                    .transpose()?,
                fps: settings.fps,
            })
        });
        Ok(Self {
            own: own.collect::<Result<_, String>>()?,
            main: load(plan.shader, &values)?,
            fps: plan.rules.fps,
            values,
        })
    }

    fn own(&self, monitor: &str) -> Option<&Own> {
        let same = |own: &&Own| own.monitor.eq_ignore_ascii_case(monitor);
        self.own.iter().find(same)
    }

    /// The wallpaper of the monitor with this name.
    pub fn wallpaper(&self, monitor: &str) -> &Wallpaper {
        let own = self.own(monitor).and_then(|own| own.wallpaper.as_ref());
        own.unwrap_or(&self.main)
    }

    /// The frame limit of the monitor with this name.
    pub fn fps(&self, monitor: &str) -> NonZeroU32 {
        let own = self.own(monitor).and_then(|own| own.fps);
        own.unwrap_or(self.fps)
    }

    /// Puts the wallpaper at `path` on the outputs (name, target, stale mark) of `monitor`.
    pub fn change<'a>(
        &mut self,
        path: PathBuf,
        monitor: Option<&str>,
        outputs: impl Iterator<Item = (&'a str, Option<&'a mut Target>, &'a mut bool)>,
    ) -> Result<(), String> {
        let wallpaper = load(path, &self.values)?;
        let mut found = monitor.is_none();
        for (name, target, stale) in outputs {
            if monitor.is_some_and(|monitor| !monitor.eq_ignore_ascii_case(name)) {
                continue;
            }
            found = true;
            if let Some(target) = target {
                target
                    .set_shader(wallpaper.source())
                    .map_err(|e| e.to_string())?;
            }
            *stale = true;
        }
        if !found {
            return Err(format!(
                "no monitor has the name {}",
                monitor.unwrap_or_default()
            ));
        }
        self.set(wallpaper, monitor);
        Ok(())
    }

    fn set(&mut self, wallpaper: Wallpaper, monitor: Option<&str>) {
        let Some(monitor) = monitor else {
            self.main = wallpaper;
            self.own.iter_mut().for_each(|own| own.wallpaper = None);
            return;
        };
        let same = |own: &&mut Own| own.monitor.eq_ignore_ascii_case(monitor);
        match self.own.iter_mut().find(same) {
            Some(own) => own.wallpaper = Some(wallpaper),
            None => self.own.push(Own {
                monitor: monitor.to_string(),
                wallpaper: Some(wallpaper),
                fps: None,
            }),
        }
    }

    /// The line of `kabe status` for a monitor.
    pub fn status(&self, monitor: &str, paused: bool) -> String {
        format!(
            "monitor {monitor}: {}, {} frames per second{}\n",
            self.wallpaper(monitor).path().display(),
            self.fps(monitor),
            if paused { ", paused" } else { "" }
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_monitor_with_its_own_table_draws_that_and_the_others_draw_the_main_wallpaper() {
        let star = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers/star-nest");
        let fps = |rate| NonZeroU32::new(rate).unwrap();
        let wallpaper = || Wallpaper::load(star.clone(), &Values::default()).unwrap();
        let show = Show {
            values: Values::default(),
            main: wallpaper(),
            fps: fps(60),
            own: vec![
                Own {
                    monitor: "DISPLAY2".to_string(),
                    wallpaper: None,
                    fps: Some(fps(30)),
                },
                Own {
                    monitor: "eDP-1".to_string(),
                    wallpaper: Some(wallpaper()),
                    fps: None,
                },
            ],
        };
        assert_eq!(show.fps("DISPLAY1"), fps(60));
        assert_eq!(show.fps("display2"), fps(30));
        assert_eq!(show.fps("eDP-1"), fps(60));
        assert!(std::ptr::eq(show.wallpaper("DISPLAY2"), &show.main));
        assert!(!std::ptr::eq(show.wallpaper("edp-1"), &show.main));
    }

    #[test]
    fn a_set_command_changes_one_monitor_or_each_one() {
        let star = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers/star-nest");
        let fps = NonZeroU32::new(60).unwrap();
        let mut show = Show {
            main: Wallpaper::load(star.clone(), &Values::default()).unwrap(),
            fps,
            own: Vec::new(),
            values: Values::default(),
        };
        let mut stale = [false, false];
        fn outputs(
            stale: &mut [bool; 2],
        ) -> impl Iterator<Item = (&str, Option<&mut Target>, &mut bool)> {
            let [first, second] = stale;
            [("DISPLAY1", None, first), ("DISPLAY2", None, second)].into_iter()
        }
        show.change(star.clone(), Some("display2"), outputs(&mut stale))
            .unwrap();
        assert_eq!(stale, [false, true]);
        assert!(std::ptr::eq(show.wallpaper("DISPLAY1"), &show.main));
        assert!(!std::ptr::eq(show.wallpaper("DISPLAY2"), &show.main));
        let error = show.change(star.clone(), Some("DISPLAY3"), outputs(&mut stale));
        assert_eq!(error, Err("no monitor has the name DISPLAY3".to_string()));
        let error = show.change(star.join("nope"), None, outputs(&mut stale));
        assert!(error.is_err());
        assert!(!std::ptr::eq(show.wallpaper("DISPLAY2"), &show.main));
        show.change(star, None, outputs(&mut stale)).unwrap();
        assert_eq!(stale, [true, true]);
        assert!(std::ptr::eq(show.wallpaper("DISPLAY2"), &show.main));
        assert!(
            show.status("DISPLAY1", true)
                .ends_with("60 frames per second, paused\n")
        );
        assert!(
            show.status("DISPLAY1", false)
                .starts_with("monitor DISPLAY1: ")
        );
    }

    #[test]
    fn the_values_of_the_settings_reach_each_wallpaper_of_the_run() {
        let star = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers/star-nest");
        let settings = "[wallpaper.star-nest]\nmousespeed = 0.5\n";
        let plan = Plan {
            shader: star.clone(),
            rules: kabe::pause::Rules {
                fps: NonZeroU32::new(60).unwrap(),
                pause_covered: true,
                on_battery: kabe::pause::OnBattery::Pause,
            },
            scale: kabe::surface::FULL_SCALE,
            monitors: std::collections::BTreeMap::new(),
            values: kabe::settings::parse(settings).unwrap().values,
        };
        let mut show = Show::load(plan).unwrap();
        let speed = |show: &Show| {
            let mut values = show.wallpaper("DISPLAY1").source().defines.iter();
            let (_, value) = values.find(|(name, _)| name == "mousespeed").unwrap();
            value.clone()
        };
        assert_eq!(speed(&show), "0.5");
        show.change(star, None, std::iter::empty()).unwrap();
        assert_eq!(speed(&show), "0.5");
    }
}
