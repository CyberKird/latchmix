use std::{collections::HashMap, fs, path::PathBuf};

/// What the user pinned for one device or app. `None` means "leave it alone".
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Pref {
    pub vol: Option<u8>,
    pub mute: Option<bool>,
}

#[derive(Default)]
pub struct Prefs {
    map: HashMap<String, Pref>,
    /// Name of every device that was seen, by endpoint id.
    names: HashMap<String, String>,
}

/// Output volume and mute of one device.
pub fn dev_key(id: &str) -> String {
    format!("dev:{id}")
}

/// An app's pin belongs to one output device: the same app can have a different volume on each.
pub fn app_key(dev_id: &str, exe: &str) -> String {
    format!("app:{dev_id}|{exe}")
}

/// The device a pin belongs to.
fn key_device(key: &str) -> Option<&str> {
    match key.strip_prefix("app:") {
        Some(r) => r.split_once('|').map(|(d, _)| d),
        None => key.strip_prefix("dev:"),
    }
}

pub fn dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("latchmix"))
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("prefs.tsv"))
}

impl Prefs {
    pub fn get(&self, key: &str) -> Pref {
        self.map.get(key).copied().unwrap_or_default()
    }

    /// Pins saved by older versions were not tied to a device ("master", "app:exe"):
    /// give them to the given device, once, and drop the old keys.
    pub fn migrate(&mut self, dev_id: &str) {
        let old: Vec<String> = self.map.keys().filter(|k| *k == "master" || (k.starts_with("app:") && !k.contains('|'))).cloned().collect();
        for k in old {
            let Some(p) = self.map.remove(&k) else { continue };
            let new = if k == "master" { dev_key(dev_id) } else { app_key(dev_id, &k["app:".len()..]) };
            self.map.entry(new).or_insert(p);
        }
    }

    /// Windows gives a device a new id after a driver, port or cable change, which would lose
    /// its pins. A device seen for the first time takes over a copy of the pins of the one
    /// with the same name that is not there now. Returns true if there is something to save.
    pub fn adopt(&mut self, live: &[(String, String)]) -> bool {
        let mut changed = false;
        for (id, name) in live {
            if self.names.get(id) == Some(name) { continue; }
            let known = self.names.contains_key(id) || self.map.keys().any(|k| key_device(k) == Some(id));
            let mut old = self.names.iter().filter(|(o, n)| *n == name && !live.iter().any(|(l, _)| l == *o)).map(|(o, _)| o.clone());
            if let (false, Some(from), None) = (known, old.next(), old.next()) {
                let copies: Vec<(String, Pref)> = self.map.iter()
                    .filter(|(k, _)| key_device(k) == Some(&from))
                    .map(|(k, p)| (k.replacen(&from, id, 1), *p))
                    .collect();
                self.map.extend(copies);
                // The old id is retired, so a later change copies from the newest one only.
                self.names.remove(&from);
            }
            self.names.insert(id.clone(), name.clone());
            changed = true;
        }
        changed
    }

    /// True if this app is pinned muted on some connected output other than `dev_id`.
    /// Windows remembers an app's mute and gives it to the app's new streams on every device,
    /// so an unpinned device must be put back instead of staying silent with it.
    pub fn muted_elsewhere(&self, dev_id: &str, exe: &str, connected: impl Fn(&str) -> bool) -> bool {
        self.map.iter().any(|(k, p)| {
            p.mute == Some(true) && k.strip_prefix("app:").and_then(|r| r.split_once('|')).is_some_and(|(d, e)| e == exe && d != dev_id && connected(d))
        })
    }

    pub fn set_vol(&mut self, key: &str, pct: u8) {
        self.map.entry(key.to_string()).or_default().vol = Some(pct.min(100));
    }

    pub fn set_mute(&mut self, key: &str, mute: Option<bool>) {
        self.map.entry(key.to_string()).or_default().mute = mute;
        self.prune(key);
    }

    pub fn forget(&mut self, key: &str) {
        self.map.remove(key);
    }

    fn prune(&mut self, key: &str) {
        if self.map.get(key) == Some(&Pref::default()) {
            self.map.remove(key);
        }
    }

    pub fn parse(text: &str) -> Prefs {
        let (mut map, mut names) = (HashMap::new(), HashMap::new());
        for line in text.lines() {
            let mut f = line.split('\t');
            if let Some(id) = line.strip_prefix("name:").and_then(|_| f.next()).and_then(|k| k.strip_prefix("name:")) {
                // The two pin columns stay "-", so older versions skip the line.
                if let Some(n) = f.nth(2).filter(|n| !n.is_empty() && !id.is_empty()) {
                    names.insert(id.to_string(), n.to_string());
                }
                continue;
            }
            let (Some(key), Some(vol), Some(mute)) = (f.next(), f.next(), f.next()) else { continue };
            let pref = Pref {
                vol: vol.parse::<u8>().ok().filter(|v| *v <= 100),
                mute: match mute { "1" => Some(true), "0" => Some(false), _ => None },
            };
            if !key.is_empty() && pref != Pref::default() {
                map.insert(key.to_string(), pref);
            }
        }
        Prefs { map, names }
    }

    pub fn serialize(&self) -> String {
        let mut keys: Vec<_> = self.map.keys().collect();
        keys.sort();
        let mut names: Vec<_> = self.names.iter().collect();
        names.sort();
        let names = names.into_iter().map(|(id, n)| format!("name:{id}\t-\t-\t{}\n", n.replace(['\t', '\n', '\r'], " ")));
        keys.into_iter()
            .map(|k| {
                let p = self.map[k];
                let vol = p.vol.map_or("-".into(), |v| v.to_string());
                let mute = p.mute.map_or("-", |m| if m { "1" } else { "0" });
                format!("{k}\t{vol}\t{mute}\n")
            })
            .chain(names)
            .collect()
    }

    pub fn load() -> Prefs {
        path().and_then(|p| fs::read_to_string(p).ok()).map(|t| Prefs::parse(&t)).unwrap_or_default()
    }

    /// Write to a temp file and rename, so a crash never leaves half a file.
    pub fn save(&self) {
        let Some(p) = path() else { return };
        let _ = fs::create_dir_all(p.parent().unwrap());
        let tmp = p.with_extension("tmp");
        if fs::write(&tmp, self.serialize()).is_ok() {
            let _ = fs::rename(&tmp, &p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_prune() {
        let mut p = Prefs::default();
        p.set_vol(&app_key("d1", "spotify.exe"), 30);
        p.set_mute(&dev_key("d1"), Some(true));
        p.set_mute(&app_key("d1", "gone.exe"), Some(true));
        p.set_mute(&app_key("d1", "gone.exe"), None);
        let q = Prefs::parse(&p.serialize());
        assert_eq!(q.get("app:d1|spotify.exe"), Pref { vol: Some(30), mute: None });
        assert_eq!(q.get("app:d2|spotify.exe"), Pref::default());
        assert_eq!(q.get("dev:d1"), Pref { vol: None, mute: Some(true) });
        assert_eq!(q.get("app:d1|gone.exe"), Pref::default());
    }

    #[test]
    fn old_pins_go_to_one_device_once() {
        let mut p = Prefs::parse("master\t40\t-\napp:spotify.exe\t30\t-\napp:d2|kept.exe\t10\t-\n");
        p.migrate("d1");
        assert_eq!(p.get("dev:d1").vol, Some(40));
        assert_eq!(p.get("app:d1|spotify.exe").vol, Some(30));
        assert_eq!(p.get("app:d2|kept.exe").vol, Some(10));
        assert_eq!(p.get("master"), Pref::default());
        assert_eq!(p.get("app:spotify.exe"), Pref::default());
        p.migrate("d2");
        assert_eq!(p.get("dev:d2"), Pref::default());
    }

    #[test]
    fn a_device_with_a_new_id_keeps_its_pins() {
        let dev = |id: &str, n: &str| (id.to_string(), n.to_string());
        let mut p = Prefs::parse("dev:d1\t40\t-\napp:d1|a.exe\t30\t1\n");
        assert!(p.adopt(&[dev("d1", "Headset"), dev("d2", "TV")]));
        let mut p = Prefs::parse(&p.serialize());
        assert!(!p.adopt(&[dev("d1", "Headset")]));
        assert!(p.adopt(&[dev("d9", "Headset")]));
        assert_eq!(p.get("dev:d9").vol, Some(40));
        assert_eq!(p.get("app:d9|a.exe"), Pref { vol: Some(30), mute: Some(true) });
        assert_eq!(p.get("dev:d1").vol, Some(40)); // the original stays
        // Two of the same name connected at once are two devices.
        p.adopt(&[dev("d9", "Headset"), dev("d10", "Headset")]);
        assert_eq!(p.get("dev:d10"), Pref::default());
    }

    #[test]
    fn a_mute_on_a_gone_device_is_ignored() {
        let p = Prefs::parse("app:gone|discord.exe\t-\t1\n");
        assert!(!p.muted_elsewhere("d1", "discord.exe", |d| d == "d1"));
        assert!(p.muted_elsewhere("d1", "discord.exe", |_| true));
    }

    #[test]
    fn garbage_lines_are_skipped() {
        let q = Prefs::parse("junk\napp:a.exe\t300\t1\napp:b.exe\t-\t-\napp:c.exe\t50\t0\n");
        assert_eq!(q.get("app:a.exe").vol, None);
        assert_eq!(q.get("app:a.exe").mute, Some(true));
        assert_eq!(q.get("app:b.exe"), Pref::default());
        assert_eq!(q.get("app:c.exe"), Pref { vol: Some(50), mute: Some(false) });
    }
}
