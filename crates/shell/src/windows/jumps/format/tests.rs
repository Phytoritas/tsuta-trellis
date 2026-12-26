use super::*;

fn put(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend(value.to_le_bytes());
}

fn fixed(bytes: &mut Vec<u8>, count: usize) {
    bytes.resize(bytes.len() + count, 0);
}

fn text(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend((value.encode_utf16().count() as u16).to_le_bytes());
    bytes.extend(value.encode_utf16().flat_map(u16::to_le_bytes));
}

fn list(version: u32) -> Vec<u8> {
    let mut b = Vec::new();
    put(&mut b, version);
    put(&mut b, 3);
    put(&mut b, 2);
    fixed(&mut b, 20);
    for (id, pin) in [(0x21, 1), (0x31, u32::MAX), (0x89, 0)] {
        fixed(&mut b, 88);
        put(&mut b, id);
        fixed(&mut b, 16);
        put(&mut b, pin);
        if version != 1 {
            fixed(&mut b, 16);
        }
        text(&mut b, r"C:\연습.txt");
        if version != 1 {
            put(&mut b, 4);
            fixed(&mut b, 4);
        }
    }
    b
}

fn link(out: &mut Vec<u8>) {
    out.extend(LINK);
    put(out, 76);
    out.extend(LINK);
    put(out, 0x80 | 4 | 32);
    fixed(out, 52);
    text(out, "창 열기");
    text(out, "/new");
    put(out, 8);
    put(out, 0xa0000007);
    put(out, 0);
}

fn categories() -> Vec<u8> {
    let mut b = Vec::new();
    for number in [2, 3, 0, 1, 2, 0xbabf_fbab, 0] {
        put(&mut b, number);
    }
    text(&mut b, "문서");
    put(&mut b, 1);
    link(&mut b);
    put(&mut b, 0xbabf_fbab);
    put(&mut b, 2);
    put(&mut b, 2);
    link(&mut b);
    link(&mut b);
    put(&mut b, 0xbabf_fbab);
    b
}

#[test]
fn a_known_windows_id_finds_its_list() {
    assert_eq!(file_id("Microsoft.Windows.Explorer"), "f01b4d95cf55d32a");
    assert_eq!(file_id("chrome"), "5d696d521de238c3");
}

#[test]
fn pinned_streams_use_pin_order_and_must_be_whole() {
    for version in [1, 3, 4, 6] {
        let mut b = list(version);
        assert_eq!(pins(&b).unwrap(), [0x89, 0x21]);
        for cut in 0..b.len() {
            assert!(pins(&b[..cut]).is_none());
        }
        b[8] = 3;
        assert!(pins(&b).is_none());
        b[8] = 2;
        b[32 + 108] = 0;
        assert!(pins(&b).is_none());
    }
    assert!(pins(&list(7)).is_none());
    let mut b = list(3);
    b[4..8].fill(255);
    assert!(pins(&b).is_none());
}

#[test]
fn categories_and_tasks_are_separate_and_links_have_exact_boundaries() {
    let b = categories();
    let groups = custom(&b).unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].name.as_deref(), Some("문서"));
    assert_eq!(groups[1].name, None);
    assert_eq!(groups[1].links.len(), 2);
    assert_eq!(groups[0].links[0], groups[1].links[1]);
    let bytes = groups[0].links[0];
    assert_eq!(standalone_link(bytes), Some(bytes));
    assert!(standalone_link(&bytes[..bytes.len() - 1]).is_none());
    for cut in 0..b.len() {
        assert!(custom(&b[..cut]).is_none());
    }
}

#[test]
fn damaged_counts_classes_and_footers_never_expose_partial_tasks() {
    let mut b = categories();
    for index in [0, 4, 8, 12, 16, 20, 24, 29, 35, 38, 54, 58, b.len() - 1] {
        b[index] ^= 255;
        assert!(custom(&b).is_none(), "byte {index}");
        b[index] ^= 255;
    }
    b.push(0);
    assert!(custom(&b).is_none());
}
