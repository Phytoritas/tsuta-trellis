use super::*;

#[test]
fn pinned_and_recent_files_are_unique_and_long_histories_leave_room_for_tasks() {
    let file = |group: Group, name: String| Jump {
        action: Action::File(PathBuf::from(format!(r"C:\{name}"))),
        name,
        group,
    };
    let task = || Jump {
        action: Action::Task(Start::from(Target::File(r"C:\Tools\Demo.exe".into()))),
        name: "New window".into(),
        group: Group::Tasks,
    };
    let mut rows = vec![
        task(),
        file(Group::Category("Letters".into()), "b".into()),
        file(Group::Recent, "a".into()),
    ];
    rows.extend((0..20).map(|num| file(Group::Recent, num.to_string())));
    rows.push(file(Group::Pinned, "A".into()));
    let rows = ordered(rows);
    assert_eq!(rows.len(), LIMIT);
    assert_eq!(rows[0].group, Group::Pinned);
    assert_eq!(rows[1].name, "0");
    assert_eq!(rows[LIMIT - 2].group, Group::Category("Letters".into()));
    assert_eq!(rows[LIMIT - 1].group, Group::Tasks);
    assert!(ordered(Vec::new()).is_empty());
}

fn saved_link(path: &Path, task: bool) -> Vec<u8> {
    use crate::text::wide;
    use windows::Win32::UI::Shell::*;
    use windows::core::{Interface, PCWSTR, w};
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        shell.SetPath(PCWSTR(wide(path).as_ptr())).unwrap();
        if task {
            shell.SetArguments(w!("--new")).unwrap();
            shell.SetDescription(w!("New window")).unwrap();
        }
        let stream = SHCreateMemStream(None).unwrap();
        shell
            .cast::<IPersistStream>()
            .unwrap()
            .Save(&stream, false)
            .unwrap();
        let mut info = STATSTG::default();
        stream.Stat(&mut info, STATFLAG_NONAME).unwrap();
        stream.Seek(0, STREAM_SEEK_SET, None).unwrap();
        let mut bytes = vec![0; info.cbSize as usize];
        stream
            .Read(bytes.as_mut_ptr().cast(), bytes.len() as u32, None)
            .ok()
            .unwrap();
        bytes
    }
}

#[test]
fn a_saved_task_can_only_start_its_own_program() {
    let _com = Apartment::single();
    let path = PathBuf::from(r"C:\Tools\Sample.exe");
    let bytes = saved_link(&path, true);
    let program = Program::new(Some(path), None);
    let data = format::standalone_link(&bytes).unwrap();
    let saved = link::load(data, &program, Group::Tasks).unwrap();
    assert_eq!(saved.name, "New window");
    assert!(matches!(saved.action, Action::Task(Start { arguments, .. }) if arguments == "--new"));
    let other = Program::new(Some(r"C:\Tools\Other.exe".into()), None);
    assert!(link::load(data, &other, Group::Tasks).is_none());
}

#[test]
fn a_pin_uses_its_numbered_link_in_the_compound_file() {
    let _com = Apartment::single();
    let path = PathBuf::from(r"C:\Tools\연습.txt");
    let link = saved_link(&path, false);
    let mut list = vec![0u8; 32 + 130 + 4];
    list[0] = 6;
    list[4] = 1;
    list[8] = 1;
    list[32 + 88] = 0x2a;
    let bytes = unsafe {
        let mode = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
        let memory = CreateILockBytesOnHGlobal(None, true).unwrap();
        let storage = StgCreateDocfileOnILockBytes(&memory, mode, 0).unwrap();
        for (name, data) in [("DestList", list), ("2a", link)] {
            let stream = storage
                .CreateStream(PCWSTR(wide(name).as_ptr()), mode, 0, 0)
                .unwrap();
            stream
                .Write(data.as_ptr().cast(), data.len() as u32, None)
                .ok()
                .unwrap();
        }
        drop(storage);
        let mut info = STATSTG::default();
        memory.Stat(&mut info, STATFLAG_NONAME.0 as u32).unwrap();
        let mut bytes = vec![0; info.cbSize as usize];
        memory
            .ReadAt(0, bytes.as_mut_ptr().cast(), bytes.len() as u32, None)
            .unwrap();
        bytes
    };
    let program = Program::new(Some(r"C:\Tools\Sample.exe".into()), None);
    let rows = pinned(&bytes, &program).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].group, Group::Pinned);
    assert_eq!(rows[0].action, Action::File(path));
    assert!(pinned(&bytes[..64], &program).is_none());
}
