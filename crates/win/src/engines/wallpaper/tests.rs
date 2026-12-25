use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

struct Fake {
    home: PathBuf,
    style: Style,
    monitors: Vec<Monitor>,
    writes: Vec<String>,
    fail: Option<String>,
}

impl Fake {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("tsuta-win-wall-{}-{number}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let style = Style { position: 3, colour: 0x123456, slideshow: None };
        let mut desk = Self { home, style, monitors: Vec::new(), writes: Vec::new(), fail: None };
        desk.add("one", 80, 60);
        desk
    }

    fn add(&mut self, id: &str, width: u32, height: u32) {
        let path = self.home.join(format!("{id}.jpg"));
        fs::write(&path, id).unwrap();
        self.monitors.push(Monitor { id: id.into(), path, width, height });
    }

    fn change(&mut self, scene: Option<Scene>) -> Result<bool> {
        change(self, &self.home.clone(), scene)
    }

    fn record(&self) -> Record {
        serde_json::from_slice(&fs::read(self.home.join(RECORD)).unwrap()).unwrap()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.home).unwrap();
    }
}

impl Desktop for Fake {
    fn monitors(&self) -> Result<Vec<Monitor>> {
        Ok(self.monitors.clone())
    }

    fn style(&self) -> Result<Style> {
        Ok(self.style.clone())
    }

    fn set(&mut self, id: &str, path: &Path) -> Result<()> {
        let record = self.record();
        assert!(record.before.contains_key(id));
        assert!(record.restoring || record.ours(path));
        if self.fail.as_deref() == Some(id) {
            return Err("refused".into());
        }
        assert!(path.as_os_str().is_empty() || path.is_file());
        self.writes.push(id.to_owned());
        self.monitors.iter_mut().find(|m| m.id == id).unwrap().path = path.to_owned();
        self.style.slideshow = None;
        Ok(())
    }

    fn position(&mut self, position: i32) -> Result<()> {
        assert!(pending(&self.home));
        self.style.position = position;
        Ok(())
    }

    fn colour(&mut self, colour: u32) -> Result<()> {
        self.style.colour = colour;
        Ok(())
    }

    fn slideshow(&mut self, show: &Slideshow) -> Result<()> {
        self.style.slideshow = Some(show.clone());
        for monitor in &mut self.monitors {
            monitor.path = show.items[0].clone().into();
        }
        if self.fail.is_some() {
            self.style.slideshow.as_mut().unwrap().milliseconds = 0;
            return Err("options refused".into());
        }
        Ok(())
    }
}

#[test]
fn each_size_is_painted_once_and_the_first_picture_survives() {
    let mut desk = Fake::new();
    let original = desk.monitors[0].path.clone();
    let before = desk.style.clone();
    desk.add("two", 80, 60);
    assert!(desk.change(Some(Scene::Hill)).unwrap());
    let hill = desk.monitors[0].path.clone();
    assert_eq!(hill, desk.monitors[1].path);
    let modified = fs::metadata(&hill).unwrap().modified().unwrap();
    let picture = crate::assets::decoded(&fs::read(&hill).unwrap(), None).unwrap();
    assert_eq!((picture.width, picture.height), (80, 60));
    assert_eq!(desk.style.position, DWPOS_FILL.0);
    assert!(desk.change(Some(Scene::Hill)).unwrap());
    assert_eq!(desk.writes, ["one", "two"]);
    assert_eq!(fs::metadata(&hill).unwrap().modified().unwrap(), modified);
    desk.add("three", 60, 80);
    desk.monitors[1].width = 160;
    assert!(desk.change(Some(Scene::Hill)).unwrap());
    assert_eq!(desk.writes, ["one", "two", "two", "three"]);
    assert_eq!(desk.record().made.len(), 3);
    assert!(desk.change(Some(Scene::Alley)).unwrap());
    assert!(!hill.exists());
    let files = desk.record().made;
    let copy = desk.record().before["one"].copy.clone();
    fs::remove_file(original).unwrap();
    desk.style.colour = 0;
    desk.change(None).unwrap();
    assert_eq!(desk.monitors[0].path, copy);
    assert_eq!(fs::read(&copy).unwrap(), b"one");
    assert_eq!(desk.monitors[1].path, desk.home.join("two.jpg"));
    assert_eq!(desk.monitors[2].path, desk.home.join("three.jpg"));
    assert_eq!(desk.style, before);
    assert!(files.iter().all(|path| !path.exists()));
    assert!(!pending(&desk.home));
}

#[test]
fn manual_change_wins_and_only_other_monitors_are_restored() {
    let mut desk = Fake::new();
    desk.add("two", 120, 80);
    desk.style.slideshow = Some(Slideshow { items: vec!["album".into()], options: 1, milliseconds: 60000 });
    desk.change(Some(Scene::Rooftop)).unwrap();
    let own = desk.home.join("chosen.png");
    desk.monitors[0].path = own.clone();
    desk.writes.clear();
    assert!(!desk.change(Some(Scene::Hill)).unwrap());
    assert!(desk.writes.is_empty());
    desk.change(None).unwrap();
    assert_eq!(desk.writes, ["two"]);
    assert_eq!(desk.monitors[0].path, own);
    assert!(desk.style.slideshow.is_none());
    assert!(!pending(&desk.home));
}

#[test]
fn a_partial_restore_is_retried_even_after_reopening() {
    let mut desk = Fake::new();
    desk.monitors[0].path = PathBuf::new();
    desk.add("two", 30, 50);
    let style = desk.style.clone();
    desk.change(Some(Scene::Crossing)).unwrap();
    desk.fail = Some("two".into());
    assert!(desk.change(None).is_err());
    assert!(pending(&desk.home));
    assert!(desk.monitors[0].path.as_os_str().is_empty());
    desk.fail = None;
    desk.change(None).unwrap();
    assert_eq!(desk.style, style);
    assert!(!pending(&desk.home));
}

#[test]
fn slideshow_and_options_must_both_be_back() {
    let mut desk = Fake::new();
    desk.style.slideshow = Some(Slideshow { items: vec!["a.jpg".into(), "b.jpg".into()], options: 1, milliseconds: 30000 });
    let style = desk.style.clone();
    desk.change(Some(Scene::Greenhouse)).unwrap();
    desk.fail = Some("options".into());
    assert!(desk.change(None).is_err());
    assert!(pending(&desk.home));
    desk.fail = None;
    desk.change(None).unwrap();
    assert_eq!(desk.style, style);
    assert!(!pending(&desk.home));
}

#[test]
fn a_failure_halfway_through_applying_preserves_the_slideshow() {
    let mut desk = Fake::new();
    desk.add("two", 120, 80);
    desk.style.slideshow = Some(Slideshow { items: vec!["album".into()], options: 1, milliseconds: 60000 });
    let before = desk.style.clone();
    desk.fail = Some("two".into());
    assert!(desk.change(Some(Scene::Hill)).is_err());
    assert!(pending(&desk.home));
    desk.fail = None;
    desk.change(None).unwrap();
    assert_eq!(desk.style, before);
    assert!(!pending(&desk.home));
}

#[test]
fn the_record_waits_for_a_missing_monitor() {
    let mut desk = Fake::new();
    desk.add("two", 80, 60);
    desk.change(Some(Scene::Hill)).unwrap();
    let other = desk.monitors.pop().unwrap();
    assert!(desk.change(None).is_err());
    assert!(pending(&desk.home) && other.path.exists());
    desk.monitors.push(other);
    desk.change(None).unwrap();
    assert_eq!(desk.monitors[1].path, desk.home.join("two.jpg"));
    assert!(!pending(&desk.home));
}

#[test]
fn uninstall_only_clears_the_wallpaper_choice() {
    let desk = Fake::new();
    let file = desk.home.join("settings.json");
    fs::write(&file, r#"{"wallpaper":true,"extra":"keep"}"#).unwrap();
    assert!(forget_wallpaper(&desk.home, true));
    assert!(fs::read_to_string(&file).unwrap().contains("true"));
    switch_off(&desk.home).unwrap();
    let settings: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(settings, serde_json::json!({"wallpaper": false, "extra": "keep"}));
}

#[test]
fn a_missing_original_or_unreadable_record_keeps_windows_untouched() {
    let mut desk = Fake::new();
    desk.add("two", 120, 60);
    fs::remove_file(&desk.monitors[1].path).unwrap();
    assert!(desk.change(Some(Scene::Hill)).is_err());
    assert!(!pending(&desk.home));
    assert_eq!(fs::read_dir(desk.home.join("wallpaper")).unwrap().count(), 0);
    fs::write(desk.home.join(RECORD), "broken").unwrap();
    assert!(desk.change(Some(Scene::Hill)).is_err());
    assert!(desk.change(None).is_err());
    assert!(pending(&desk.home));
    assert!(desk.writes.is_empty());
}
