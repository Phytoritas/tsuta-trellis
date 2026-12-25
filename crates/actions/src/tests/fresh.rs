use super::*;
use crate::{
    fresh::{self, Fresh},
    native::required,
};

fn count(folder: &Path) -> usize {
    fs::read_dir(folder).unwrap().count()
}

#[test]
fn an_unfinished_file_disappears_with_its_handle() {
    let tmp = Temp::new();
    let mut file = Fresh::create(tmp.0.join("half")).unwrap();
    file.write(b"half of the contents").unwrap();
    assert_eq!(count(&tmp.0), 1);
    drop(file);
    assert_eq!(count(&tmp.0), 0);
}

#[test]
fn the_short_way_keeps_contents_times_and_attributes() {
    let tmp = Temp::new();
    let from = tmp.0.join("from.txt");
    fs::write(&from, b"contents").unwrap();
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    fs::File::options()
        .write(true)
        .open(&from)
        .unwrap()
        .set_modified(time)
        .unwrap();
    let mut permissions = fs::metadata(&from).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&from, permissions.clone()).unwrap();
    let meta = required(&from).unwrap();
    for new_folder in [false, true] {
        let to = tmp.0.join(format!("to {new_folder}"));
        let stamp = fresh::copy(&from, &to, &meta, new_folder).unwrap();
        assert_eq!(stamp, crate::native::Stamp::of(&to).unwrap());
        assert_eq!(fs::read(&to).unwrap(), b"contents");
        let copied = required(&to).unwrap();
        assert_eq!(copied.last_write_time(), meta.last_write_time());
        assert_eq!(copied.creation_time(), meta.creation_time());
        assert_eq!(copied.file_attributes(), meta.file_attributes());
        // A taken name is left as it is.
        assert!(fresh::copy(&from, &to, &meta, new_folder).is_none());
        assert_eq!(fs::read(&to).unwrap(), b"contents");
        clear_readonly(&to);
    }
    clear_readonly(&from);
    assert_eq!(count(&tmp.0), 3);
}

fn clear_readonly(path: &Path) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions).unwrap();
}

#[test]
fn files_with_more_to_them_and_changed_ones_take_the_general_way() {
    let tmp = Temp::new();
    let from = tmp.0.join("from.txt");
    fs::write(&from, b"contents").unwrap();
    let old = required(&from).unwrap();
    fs::write(&from, b"longer contents").unwrap();
    assert!(fresh::copy(&from, &tmp.0.join("to"), &old, true).is_none());
    fs::write(tmp.0.join("from.txt:note"), b"note").unwrap();
    let meta = required(&from).unwrap();
    assert!(fresh::copy(&from, &tmp.0.join("to"), &meta, true).is_none());
    assert_eq!(count(&tmp.0), 1);
}

#[test]
fn a_tree_of_small_files_arrives_whole_and_one_locked_file_is_named() {
    let tmp = Temp::new();
    let tree = tmp.0.join("tree");
    let into = dir(tmp.0.join("into"));
    for i in 0..90 {
        let folder = dir(tree.join(format!("{:02}", i % 15)));
        fs::write(folder.join(format!("{i}.txt")), i.to_string().repeat(i)).unwrap();
    }
    fs::write(tree.join(r"07\7.txt:note"), b"note").unwrap();
    for (day, folder) in fs::read_dir(&tree).unwrap().enumerate() {
        let time = std::time::UNIX_EPOCH + Duration::from_secs(1_500_000_000 + day as u64 * 86_400);
        fs::OpenOptions::new()
            .write(true)
            .custom_flags(0x0200_0000)
            .open(folder.unwrap().path())
            .unwrap()
            .set_modified(time)
            .unwrap();
    }
    let locked = tree.join(r"11\41.txt");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();
    let client = Client::new();
    let status = client.finish(client.actions.run(copy(&tree, &into)), None);
    drop(held);
    assert_eq!(status.failures.len(), 1);
    assert_eq!(status.failures[0].reason, Reason::InUse);
    assert_eq!(status.stayed, [locked]);
    let target = into.join("tree");
    assert_eq!(fs::read(target.join(r"07\7.txt:note")).unwrap(), b"note");
    for i in 0..90 {
        let path = target
            .join(format!("{:02}", i % 15))
            .join(format!("{i}.txt"));
        if i == 41 {
            assert!(!path.exists());
        } else {
            assert_eq!(fs::read_to_string(path).unwrap(), i.to_string().repeat(i));
        }
    }
    for folder in fs::read_dir(&target).unwrap() {
        let folder = folder.unwrap();
        let source = tree.join(folder.file_name());
        assert_eq!(
            folder.metadata().unwrap().last_write_time(),
            fs::metadata(source).unwrap().last_write_time()
        );
        for file in fs::read_dir(folder.path()).unwrap() {
            let name = file.unwrap().file_name();
            assert!(!name.to_string_lossy().starts_with(".trellis-"));
        }
    }
    client.undo();
    assert_eq!(count(&into), 0);
}
