use super::*;
use std::cell::Cell;
use std::path::PathBuf;

const LIGHT: Theme = Theme { dark: false, follow: false };
const DARK: Theme = Theme { dark: true, follow: false };

#[derive(Default)]
struct Fake {
    values: BTreeMap<Field, Value>,
    writes: Vec<Field>,
    fail: Option<Field>,
    broadcasts: Cell<usize>,
}

impl Registry for Fake {
    fn read(&self, field: Field) -> Result<Option<Value>> {
        Ok(self.values.get(&field).cloned())
    }

    fn write(&mut self, field: Field, value: &Option<Value>) -> Result<()> {
        if self.fail == Some(field) {
            return Err("refused".into());
        }
        self.writes.push(field);
        if let Some(value) = value {
            self.values.insert(field, value.clone());
        } else {
            self.values.remove(&field);
        }
        Ok(())
    }

    fn announce(&self) {
        self.broadcasts.set(self.broadcasts.get() + 1);
    }
}

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tsuta-colours-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join(FILE)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn all_shades_and_bytes_of_the_original_return() {
    let place = Place::new("shades");
    let file = place.file();
    let mut fake = Fake::default();
    fake.values.insert(AccentPalette, Value::Palette([13; 32]));
    fake.values.insert(AutoColorization, Value::Number(1));
    fake.values.insert(ColorizationColor, Value::Number(0x12345678));
    let before = fake.values.clone();
    change(&mut fake, &file, Some(LIGHT)).unwrap();
    assert_eq!(fake.values.len(), ALL.len());
    assert_eq!(fake.values[&ColorizationColor], Value::Number(0xc4016e3d));
    assert_eq!(fake.values[&AccentColorMenu], Value::Number(0xff3d6e01));
    assert_eq!(fake.values[&AutoColorization], Value::Number(0));
    assert_eq!(fake.values[&SystemUsesLightTheme], Value::Number(1));
    let Value::Palette(bytes) = &fake.values[&AccentPalette] else { panic!() };
    assert_eq!(&bytes[12..16], &[1, 110, 61, 0]);
    assert_eq!(&bytes[28..], &[13; 4]);
    assert!(bytes[..28].as_chunks::<4>().0.iter().all(|c| c[3] == 0));
    let last = fake.writes.len();
    change(&mut fake, &file, Some(LIGHT)).unwrap();
    assert_eq!(fake.writes.len(), last);
    assert_eq!(fake.broadcasts.get(), 1);
    change(&mut fake, &file, Some(DARK)).unwrap();
    assert_eq!(fake.values[&AppsUseLightTheme], Value::Number(0));
    assert_eq!(fake.values[&AccentColorMenu], Value::Number(0xffb1e893));
    assert_eq!(fake.values[&StartColorMenu], Value::Number(0xff557a27));
    change(&mut fake, &file, None).unwrap();
    assert_eq!(fake.values, before);
    assert!(!file.exists());
    assert_eq!(fake.broadcasts.get(), 3);
}

#[test]
fn following_windows_releases_the_app_mode_and_never_echoes_it() {
    let place = Place::new("follow");
    let file = place.file();
    let mut fake = Fake::default();
    fake.values.insert(AppsUseLightTheme, Value::Number(1));
    change(&mut fake, &file, Some(DARK)).unwrap();
    change(&mut fake, &file, Some(Theme { follow: true, ..LIGHT })).unwrap();
    assert_eq!(fake.values[&AppsUseLightTheme], Value::Number(1));
    fake.values.insert(AppsUseLightTheme, Value::Number(0));
    fake.values.insert(EnableTransparency, Value::Number(0));
    fake.values.insert(AccentColorMenu, Value::Number(123));
    fake.writes.clear();
    change(&mut fake, &file, Some(Theme { follow: true, ..DARK })).unwrap();
    assert!(!fake.writes.contains(&AppsUseLightTheme));
    assert_eq!(fake.values[&SystemUsesLightTheme], Value::Number(0));
    change(&mut fake, &file, Some(LIGHT)).unwrap();
    assert_eq!(fake.values[&AppsUseLightTheme], Value::Number(1));
    change(&mut fake, &file, None).unwrap();
    assert_eq!(fake.values.len(), 3);
    assert_eq!(fake.values[&AppsUseLightTheme], Value::Number(0));
    assert_eq!(fake.values[&EnableTransparency], Value::Number(0));
    assert_eq!(fake.values[&AccentColorMenu], Value::Number(123));
}

#[test]
fn a_crash_between_two_writes_and_a_failed_restore_can_both_be_retried() {
    let place = Place::new("restart");
    let file = place.file();
    let mut fake = Fake::default();
    change(&mut fake, &file, Some(LIGHT)).unwrap();
    fake.fail = Some(AccentColor);
    assert!(change(&mut fake, &file, Some(DARK)).is_err());
    assert!(file.exists());
    assert_eq!(fake.values[&AppsUseLightTheme], Value::Number(0));
    assert_eq!(fake.values[&AccentColorMenu], Value::Number(0xff3d6e01));
    fake.values.insert(ColorPrevalence, Value::Number(0));
    assert!(change(&mut fake, &file, None).is_err());
    assert!(file.exists());
    assert_eq!(fake.values.len(), 2);
    fake.fail = None;
    change(&mut fake, &file, None).unwrap();
    assert_eq!(fake.values, BTreeMap::from([(ColorPrevalence, Value::Number(0))]));
    assert!(!file.exists());
}

#[test]
fn a_quit_that_ran_out_of_time_does_not_look_like_a_choice_of_the_user() {
    let place = Place::new("late");
    let file = place.file();
    let mut fake = Fake::default();
    fake.values.insert(AppsUseLightTheme, Value::Number(0));
    fake.values.insert(AccentColorMenu, Value::Number(0xff2311e8));
    let before = fake.values.clone();
    change(&mut fake, &file, Some(LIGHT)).unwrap();
    let ours = fake.values.clone();
    fake.fail = Some(AccentPalette);
    assert!(change(&mut fake, &file, None).is_err());
    assert_eq!(fake.values[&AppsUseLightTheme], Value::Number(0));
    assert!(file.exists());
    fake.fail = None;
    change(&mut fake, &file, Some(LIGHT)).unwrap();
    assert_eq!(fake.values, ours);
    change(&mut fake, &file, None).unwrap();
    assert_eq!(fake.values, before);
    assert!(!file.exists());
}

#[test]
fn a_damaged_record_never_becomes_a_new_original() {
    let place = Place::new("broken");
    let file = place.file();
    fs::write(&file, "broken").unwrap();
    let mut fake = Fake::default();
    assert!(change(&mut fake, &file, Some(DARK)).is_err());
    assert!(change(&mut fake, &file, None).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), "broken");
    assert!(fake.writes.is_empty());
}

#[test]
fn uninstall_changes_only_the_windows_colour_switch() {
    let place = Place::new("uninstall");
    let file = place.0.join(crate::settings::SETTINGS);
    fs::write(&file, r#"{"windows_colours":true,"wallpaper":true,"next":7}"#).unwrap();
    assert!(super::super::forget_colours(&place.0, true));
    assert!(fs::read_to_string(&file).unwrap().contains(r#""windows_colours":true"#));
    super::super::personal::switch_off(&place.0, "windows_colours").unwrap();
    let settings: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(settings, serde_json::json!({"windows_colours":false, "wallpaper":true, "next":7}));
}
