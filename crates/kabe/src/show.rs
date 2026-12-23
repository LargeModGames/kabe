//! The wallpapers of a run: what each monitor draws.

// Only a backend uses the show of a run.
#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use kabe::aa::Aa;
use kabe::command::Monitor;
use kabe::pause::Rules;
use kabe::render::Area;
use kabe::settings::Values;
use kabe::surface::Target;
use kabe::wallpaper::Wallpaper;

use crate::args::Plan;

/// What one monitor draws when it differs from the main wallpaper.
struct Own {
    monitor: String,
    wallpaper: Option<Wallpaper>,
    fps: Option<NonZeroU32>,
    aa: Option<Aa>,
}

/// Makes the plan of a run from a settings file: the file of a `reload` command, or with
/// `None` the file of the start.
pub type Replan = Rc<dyn Fn(Option<&Path>) -> Result<Plan, String>>;

/// The answer to a `reload` command whose settings have another render scale than the run.
pub const NEW_SCALE: &str = "ok\nthe render scale changes with the next run\n";

/// What a run draws: the main wallpaper, and what single monitors draw in its place.
pub struct Show {
    main: Wallpaper,
    fps: NonZeroU32,
    aa: Aa,
    own: Vec<Own>,
    /// The values that the settings give to wallpapers.
    values: Values,
    replan: Replan,
}

/// Reads a wallpaper and prints its notes: a value that does not fit it, or that nothing sets.
pub fn load(path: PathBuf, values: &Values) -> Result<Wallpaper, String> {
    let wallpaper = Wallpaper::load(path, values)?;
    for note in wallpaper.notes() {
        eprintln!("kabe: {note}");
    }
    Ok(wallpaper)
}

impl Show {
    /// Makes the plan of the start and reads its wallpapers. The result has the pause rules
    /// and the render scale of the plan.
    pub fn start(replan: Replan) -> Result<(Self, Rules, NonZeroU32), String> {
        let plan = replan(None)?;
        let (rules, scale) = (plan.rules, plan.scale);
        Ok((Self::load(plan, replan)?, rules, scale))
    }

    /// Reads each wallpaper of `plan`.
    fn load(plan: Plan, replan: Replan) -> Result<Self, String> {
        let values = plan.values;
        let own = plan.monitors.into_iter().map(|(monitor, settings)| {
            Ok(Own {
                monitor,
                wallpaper: settings
                    .shader
                    .map(|path| load(path, &values))
                    .transpose()?,
                fps: settings.fps,
                aa: settings.aa,
            })
        });
        Ok(Self {
            own: own.collect::<Result<_, String>>()?,
            main: load(plan.shader, &values)?,
            fps: plan.rules.fps,
            aa: plan.aa,
            values,
            replan,
        })
    }

    /// Reads the settings again, from `file` or from the file of the start, and puts each
    /// wallpaper that differs on its output (name, target, stale mark). The result has the
    /// pause rules and the render scale of the new plan.
    pub fn reload<'a>(
        &mut self,
        file: Option<&Path>,
        outputs: impl Iterator<Item = (&'a str, Option<&'a mut Target>, &'a mut bool)>,
    ) -> Result<(Rules, NonZeroU32), String> {
        let plan = (self.replan)(file)?;
        let (rules, scale) = (plan.rules, plan.scale);
        let new = Self::load(plan, Rc::clone(&self.replan))?;
        for (name, target, stale) in outputs {
            let (source, old) = (new.wallpaper(name).source(), self.wallpaper(name).source());
            let aa = new.aa(name);
            if source == old && aa == self.aa(name) {
                continue;
            }
            if let Some(target) = target {
                // A method with its own entry point and a new shader both compile. Moved text
                // needs no new shader.
                if target.set_aa(aa) || !source.same_shader(&old) {
                    target.set_shader(source).map_err(|e| e.to_string())?;
                } else {
                    target.set_layers(source);
                }
            }
            *stale = true;
        }
        *self = new;
        Ok((rules, scale))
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

    /// The frame limit of the monitor with this name: that of the settings, or the lower
    /// one that its wallpaper asks for.
    pub fn fps(&self, monitor: &str) -> NonZeroU32 {
        let own = self.own(monitor).and_then(|own| own.fps);
        let limit = own.unwrap_or(self.fps);
        let needed = self.wallpaper(monitor).fps();
        needed.map_or(limit, |needed| limit.min(needed))
    }

    /// The anti-aliasing method of the monitor with this name.
    pub fn aa(&self, monitor: &str) -> Aa {
        let own = self.own(monitor).and_then(|own| own.aa);
        own.unwrap_or(self.aa)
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
                aa: None,
            }),
        }
    }

    /// What `kabe state` says about a monitor of this size.
    pub fn monitor(&self, name: &str, size: [u32; 2], paused: bool, free: Area) -> Monitor {
        Monitor {
            name: name.to_string(),
            size,
            fps: self.fps(name).get(),
            paused,
            free: free.pixels(size).map(|side| side.round() as u32),
            wallpaper: self.wallpaper(name).origin().to_path_buf(),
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
    use std::collections::BTreeMap;

    use kabe::pause::OnBattery;
    use kabe::settings::Monitor as Table;
    use kabe::surface::FULL_SCALE;

    use super::*;

    /// A plan maker for a show that never reads its settings again.
    fn fixed() -> Replan {
        Rc::new(|_| Err("no settings".to_string()))
    }

    fn plan(shader: PathBuf, fps: u32, settings: &str) -> Plan {
        Plan {
            shader,
            rules: Rules {
                fps: NonZeroU32::new(fps).unwrap(),
                pause_covered: true,
                on_battery: OnBattery::Pause,
            },
            scale: FULL_SCALE,
            aa: Aa::Off,
            monitors: BTreeMap::new(),
            values: kabe::settings::parse(settings).unwrap().values,
        }
    }

    #[test]
    fn a_monitor_with_its_own_table_draws_that_and_the_others_draw_the_main_wallpaper() {
        let star = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers/star-nest");
        let fps = |rate| NonZeroU32::new(rate).unwrap();
        let wallpaper = || Wallpaper::load(star.clone(), &Values::default()).unwrap();
        let show = Show {
            values: Values::default(),
            replan: fixed(),
            main: wallpaper(),
            fps: fps(60),
            aa: Aa::Fxaa,
            own: vec![
                Own {
                    monitor: "DISPLAY2".to_string(),
                    wallpaper: None,
                    fps: Some(fps(30)),
                    aa: Some(Aa::Taa),
                },
                Own {
                    monitor: "eDP-1".to_string(),
                    wallpaper: Some(wallpaper()),
                    fps: None,
                    aa: None,
                },
            ],
        };
        assert_eq!(show.aa("display2"), Aa::Taa);
        assert_eq!(show.aa("eDP-1"), Aa::Fxaa);
        assert_eq!(show.fps("DISPLAY1"), fps(60));
        assert_eq!(show.fps("display2"), fps(30));
        assert_eq!(show.fps("eDP-1"), fps(60));
        assert!(std::ptr::eq(show.wallpaper("DISPLAY2"), &show.main));
        assert!(!std::ptr::eq(show.wallpaper("edp-1"), &show.main));
    }

    #[test]
    fn a_wallpaper_that_needs_fewer_frames_lowers_the_limit_of_its_monitors() {
        let root = std::env::temp_dir().join(format!("kabe-show-fps-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let shader = "fn main_image(p: vec2<f32>) -> vec4<f32> {\n    return vec4<f32>(0.0);\n}\n";
        std::fs::write(root.join("slow.wgsl"), shader).unwrap();
        std::fs::write(
            root.join("wallpaper.toml"),
            "shader = \"slow.wgsl\"\nfps = 10\n",
        )
        .unwrap();
        let star = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers/star-nest");
        let mut plan = plan(root.clone(), 60, "");
        let table = |shader: Option<PathBuf>, fps| Table {
            shader,
            fps: NonZeroU32::new(fps),
            aa: None,
        };
        let monitors = [
            ("LOWER", table(None, 5)),
            ("HIGHER", table(None, 144)),
            ("OTHER", table(Some(star.clone()), 30)),
        ];
        plan.monitors = monitors
            .map(|(name, table)| (name.to_string(), table))
            .into();
        let mut show = Show::load(plan, fixed()).unwrap();
        let limits = |show: &Show| ["MAIN", "LOWER", "HIGHER", "OTHER"].map(|m| show.fps(m).get());
        assert_eq!(limits(&show), [10, 5, 10, 30]);
        // Another wallpaper on each monitor brings the limits of the settings back.
        show.change(star, None, std::iter::empty()).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(limits(&show), [60, 5, 144, 30]);
    }

    #[test]
    fn a_set_command_changes_one_monitor_or_each_one() {
        let star = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers/star-nest");
        let fps = NonZeroU32::new(60).unwrap();
        let mut show = Show {
            main: Wallpaper::load(star.clone(), &Values::default()).unwrap(),
            fps,
            aa: Aa::Off,
            own: Vec::new(),
            values: Values::default(),
            replan: fixed(),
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
        let mut show = Show::load(plan(star.clone(), 60, settings), fixed()).unwrap();
        let speed = |show: &Show| {
            let mut values = show.wallpaper("DISPLAY1").source().defines.iter();
            let (_, value) = values.find(|(name, _)| name == "mousespeed").unwrap();
            value.clone()
        };
        assert_eq!(speed(&show), "0.5");
        show.change(star, None, std::iter::empty()).unwrap();
        assert_eq!(speed(&show), "0.5");
    }

    #[test]
    fn a_reload_takes_the_new_plan_and_marks_each_output_whose_wallpaper_differs() {
        let star = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wallpapers/star-nest");
        let tide = star.with_file_name("fields-tide");
        // The plan of the start, then the plan of each settings file by its name.
        let plans = {
            let (star, tide) = (star.clone(), tide.clone());
            move |file: Option<&Path>| match file.and_then(Path::to_str) {
                None => Ok(plan(star.clone(), 60, "")),
                Some("same") => Ok(plan(star.clone(), 30, "")),
                Some("values") => Ok(plan(star.clone(), 30, "[values]\nmousespeed = 0.5\n")),
                Some("aa") => {
                    let mut plan = plan(star.clone(), 30, "[values]\nmousespeed = 0.5\n");
                    plan.aa = Aa::Smaa;
                    Ok(plan)
                }
                Some("monitor") => {
                    let mut plan = plan(star.clone(), 144, "");
                    let table = Table {
                        shader: Some(tide.clone()),
                        fps: NonZeroU32::new(24),
                        aa: None,
                    };
                    plan.monitors.insert("DISPLAY2".to_string(), table);
                    plan.scale = NonZeroU32::new(50).unwrap();
                    Ok(plan)
                }
                Some(other) => Err(format!("cannot read the settings in {other}")),
            }
        };
        let (mut show, rules, scale) = Show::start(Rc::new(plans)).unwrap();
        assert_eq!((rules.fps.get(), scale), (60, FULL_SCALE));
        let mut reload = |file: &str| {
            let mut stale = [false, false];
            let [first, second] = &mut stale;
            let outputs = [("DISPLAY1", None, first), ("DISPLAY2", None, second)];
            let result = show.reload(Some(Path::new(file)), outputs.into_iter());
            let limits = ["DISPLAY1", "DISPLAY2"].map(|name| show.fps(name).get());
            let tide = show.wallpaper("DISPLAY2").origin().ends_with("fields-tide");
            (
                result.map(|(rules, scale)| (rules.fps.get(), scale.get())),
                stale,
                limits,
                tide,
            )
        };
        assert_eq!(
            reload("same"),
            (Ok((30, 100)), [false, false], [30, 30], false)
        );
        assert_eq!(
            reload("values"),
            (Ok((30, 100)), [true, true], [30, 30], false)
        );
        assert_eq!(reload("aa"), (Ok((30, 100)), [true, true], [30, 30], false));
        assert_eq!(
            reload("monitor"),
            (Ok((144, 50)), [true, true], [144, 24], true)
        );
        let error = Err("cannot read the settings in nope".to_string());
        assert_eq!(reload("nope"), (error, [false, false], [144, 24], true));
        let taskbar = Area::inside([1920.0, 1080.0], [0.0, 0.0, 0.0, 48.0]);
        let state = show.monitor("DISPLAY2", [1920, 1080], true, taskbar);
        assert_eq!(
            (state.fps, state.paused, state.size, state.free),
            (24, true, [1920, 1080], [0, 0, 1920, 1032])
        );
        assert!(state.wallpaper.is_absolute() && state.wallpaper.ends_with("fields-tide"));
    }
}
