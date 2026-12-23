//! Shared state (audio model + pinned prefs) and the operations the UI performs on it.
use crate::{
    audio::Audio,
    routing,
    store::{app_key, dev_key, Prefs},
};
use std::{cell::RefCell, time::{Duration, Instant}};

pub struct App {
    pub audio: Audio,
    pub prefs: Prefs,
    burst: u32,
    burst_start: Instant,
    pause_until: Instant,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

pub fn install(a: App) {
    APP.with(|c| *c.borrow_mut() = Some(a));
}

pub fn uninstall() {
    APP.with(|c| c.borrow_mut().take());
}

/// Short, non-reentrant access. Returns None if a borrow is already live (nested message).
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|c| c.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

/// One slider row: an output device (`exe` is None) or an app playing on one.
/// `id` is the pref key, so it is unique per device and per app on that device.
#[derive(Clone)]
pub struct Row {
    pub id: String,
    pub dev: String,
    pub exe: Option<String>,
    pub name: String,
    pub path: Option<String>,
    pub vol: f32,
    pub mute: bool,
    pub pinned: bool,
    /// Where an app plays, shown as a button. None when there is nothing to choose from.
    pub device: Option<String>,
}

impl Row {
    pub fn is_device(&self) -> bool {
        self.exe.is_none()
    }
}

/// "Speakers (Realtek Audio)" -> "Speakers": the part in brackets is the driver name.
pub fn short_name(name: &str) -> &str {
    name.split(" (").next().unwrap_or(name).trim()
}

impl App {
    pub fn new(audio: Audio, mut prefs: Prefs) -> App {
        if let Some(d) = audio.default_device() {
            prefs.migrate(&d.id);
        }
        let now = Instant::now();
        let mut a = App { audio, prefs, burst: 0, burst_start: now, pause_until: now };
        a.adopt();
        a
    }

    /// Remember the connected devices by name and carry pins over to a device that got a new id.
    pub fn adopt(&mut self) {
        let live: Vec<(String, String)> = self.audio.devices.iter().map(|d| (d.id.clone(), d.name.clone())).collect();
        if self.prefs.adopt(&live) {
            self.prefs.save();
        }
    }

    /// Short name of a device, or the full one when two connected devices share the short one.
    fn label<'a>(&self, name: &'a str) -> &'a str {
        let short = short_name(name);
        if self.audio.devices.iter().filter(|d| short_name(&d.name) == short).count() > 1 { name } else { short }
    }

    /// Every active output device with its own volume and mute, each followed by the apps playing on it.
    /// The default device comes first.
    pub fn rows(&self) -> Vec<Row> {
        if self.audio.devices.is_empty() {
            return vec![Row { id: String::new(), dev: String::new(), exe: None, name: "No output device".into(), path: None, vol: 0.0, mute: false, pinned: false, device: None }];
        }
        let pinned = |k: &str| self.prefs.get(k) != Default::default();
        let routable = self.audio.devices.len() > 1 && routing::available();
        let mut rows = vec![];
        for d in self.audio.ordered() {
            let id = dev_key(&d.id);
            rows.push(Row { pinned: pinned(&id), id, dev: d.id.clone(), exe: None, name: d.name.clone(), path: None, vol: d.vol(), mute: d.mute(), device: None });
            rows.extend(self.audio.apps_on(d).into_iter().map(|a| {
                let id = app_key(&d.id, &a.key);
                // Windows moves a running stream only when it starts again, so the button shows
                // where the app is set to play, marked with an arrow while it is still elsewhere.
                let label = routable.then(|| match self.chosen(&a.key) {
                    Some(c) if c.id != d.id => format!("→ {}", self.label(&c.name)),
                    Some(c) => self.label(&c.name).to_string(),
                    None => self.label(&a.device).to_string(),
                });
                Row { pinned: pinned(&id), id, dev: d.id.clone(), device: label, exe: Some(a.key), name: a.name, path: a.path, vol: a.vol, mute: a.mute }
            }));
        }
        rows
    }

    /// The device an app was sent to with the device button, if any.
    fn chosen(&self, exe: &str) -> Option<&crate::audio::Device> {
        let id = self.audio.pids(exe).first().and_then(|p| routing::get(*p))?;
        self.audio.device(&id)
    }

    /// Raw peaks for all rows, same ids as `rows()`.
    pub fn peaks(&self) -> Vec<(String, f32)> {
        let mut v = vec![];
        for d in &self.audio.devices {
            v.push((dev_key(&d.id), d.peak()));
            v.extend(self.audio.app_peaks_on(d).into_iter().map(|(k, p)| (app_key(&d.id, &k), p)));
        }
        v
    }

    /// Set and pin a volume. Moving the slider while muted unmutes, like Windows does.
    pub fn pin_vol(&mut self, row: &Row, pct: u8) {
        let Some(d) = self.audio.device(&row.dev) else { return };
        let v = pct.min(100) as f32 / 100.0;
        let muted = match &row.exe {
            Some(k) => {
                self.audio.set_app_vol(&row.dev, k, v);
                self.audio.apps_on(d).iter().any(|a| a.key == *k && a.mute)
            }
            None => {
                d.set_vol(v);
                d.mute()
            }
        };
        self.prefs.set_vol(&row.id, pct);
        if muted {
            match &row.exe {
                Some(k) => self.audio.set_app_mute(&row.dev, k, false),
                None => d.set_mute(false),
            }
            self.prefs.set_mute(&row.id, None);
        }
    }

    pub fn toggle_mute(&mut self, row: &Row) {
        let Some(d) = self.audio.device(&row.dev) else { return };
        let now_muted = match &row.exe {
            Some(k) => {
                let m = !self.audio.apps_on(d).iter().any(|a| a.key == *k && a.mute);
                self.audio.set_app_mute(&row.dev, k, m);
                m
            }
            None => {
                let m = !d.mute();
                d.set_mute(m);
                m
            }
        };
        self.prefs.set_mute(&row.id, Some(now_muted));
    }

    /// Mute or unmute the current default output (tray middle click).
    pub fn toggle_default_mute(&mut self) {
        let Some(d) = self.audio.default_device() else { return };
        let m = !d.mute();
        d.set_mute(m);
        let key = dev_key(&d.id);
        self.prefs.set_mute(&key, Some(m));
    }

    /// Output devices to offer for an app, and the one it is pinned to (None = follows default).
    pub fn route_choices(&self, key: &str) -> (Vec<(String, String)>, Option<String>) {
        let devices = self.audio.devices.iter().map(|d| (d.id.clone(), self.label(&d.name).to_string())).collect();
        let current = self.audio.pids(key).first().and_then(|p| routing::get(*p));
        (devices, current)
    }

    /// Send an app to a device (None = back to the system default). Windows remembers this itself.
    pub fn route(&self, key: &str, device_id: Option<&str>) {
        routing::set(&self.audio.pids(key), device_id);
    }

    pub fn forget(&mut self, row: &Row) {
        self.prefs.forget(&row.id);
    }

    /// Re-apply pinned values. A runaway fight with an app that keeps resetting itself
    /// pauses enforcement for a few seconds instead of spinning. Returns true while paused:
    /// the caller tries again later, since no event may come after the pause.
    pub fn enforce(&mut self) -> bool {
        let now = Instant::now();
        if now < self.pause_until {
            return true;
        }
        let fixes = self.audio.enforce(&self.prefs);
        if now - self.burst_start > Duration::from_secs(1) {
            self.burst = 0;
            self.burst_start = now;
        }
        self.burst += fixes;
        if self.burst > 40 {
            self.pause_until = now + Duration::from_secs(5);
            return true;
        }
        false
    }
}
