//! What stands in the windows of the approved pictures. Those files do not exist, so nobody could look into them.

use super::faces::{Block, Column, Face, Inside, Kind};
use crate::demo::{self, FOLDER, TRELLIS};
use std::path::{Path, PathBuf};
use trellis_files::api::{FileTime, ThumbnailKey};

/// Whether a path belongs to the pictures.
pub fn holds(path: &Path) -> bool {
    path.starts_with(FOLDER)
}

pub fn key(path: PathBuf, edge: u32) -> ThumbnailKey {
    ThumbnailKey { path, modified: FileTime(0), size: 0, edge }
}

/// The photos that belong into a window.
pub fn photos(inside: &Inside, face: &Face) -> Vec<PathBuf> {
    match inside {
        Inside::Blocks(blocks) => {
            let photo = |block: &Block| if let Block::Photo(path) = block { Some(path.clone()) } else { None };
            blocks.iter().filter_map(photo).collect()
        }
        Inside::Slides(slides, _) => slides.iter().map(|slide| slide.1.clone()).collect(),
        Inside::Columns(_) => {
            ["익어 가는 화방.jpg", "수확한 열매.jpg", "첫 화방 개화.jpg", "토마토 잎.jpg", "오후의 온실.jpg", "어린 모종.jpg"]
                .map(demo::path_of)
                .to_vec()
        }
        _ => face.path.iter().filter(|_| face.kind == Kind::Photo).cloned().collect(),
    }
}

/// None for every real window.
pub fn inside(face: &Face) -> Option<Inside> {
    // Real programs are known by a whole path or by their name in Windows.
    let is_drawn = face.path.as_deref().is_some_and(holds) || matches!(&*face.app, "edge" | "notes" | TRELLIS);
    if !is_drawn {
        return None;
    }
    let photo = |name: &str| demo::path_of(name);
    Some(match &*face.name {
        "토마토 안내서.docx" => Inside::Blocks(vec![
            Block::Small("3장"),
            Block::Title("익어 가는 차례"),
            Block::Text(
                "토마토 한 화방의 열매는 한꺼번에 붉어지지 않습니다. 줄기에 가까운 꽃이 먼저 피고, 먼저 핀 꽃이 먼저 열매가 되어 차례로 익습니다.",
            ),
            Block::Photo(photo("익어 가는 화방.jpg")),
            Block::Note("그림 7. 줄기 쪽부터 익어 가는 화방"),
            Block::Text(
                "열매 끝에 붉은 기가 돌면 아침마다 같은 자리에서 사진을 남겨 둡니다. 며칠 치를 나란히 놓으면 색이 번지는 방향이 한눈에 보입니다.",
            ),
            Block::Text("수확은 이른 아침에 시작하고, 꼭지를 살짝 꺾어 떼어 냅니다."),
        ]),
        "12월 온실 기록.xlsx" => Inside::Rows {
            head: vec!["날짜", "낮 기온", "밤 기온", "습도", "물 준 양", "적은 말"],
            rows: vec![
                vec!["12.12", "23.4", "16.1", "72%", "2.3 L", "맑음"],
                vec!["12.13", "22.8", "15.9", "74%", "2.2 L", ""],
                vec!["12.14", "24.1", "16.2", "71%", "2.4 L", "맑음"],
                vec!["12.15", "23.6", "16", "73%", "2.3 L", "첫 화방 착색"],
                vec!["12.16", "21.9", "15.8", "78%", "1.9 L", "흐림"],
                vec!["12.17", "22.4", "15.9", "76%", "2.0 L", ""],
                vec!["12.18", "24.8", "16.4", "69%", "2.6 L", "맑음"],
                vec!["12.19", "25.2", "16.7", "67%", "2.7 L", "환기 두 번"],
                vec!["12.20", "24.4", "", "70%", "2.5 L", ""],
                vec!["12.21", "22", "15.7", "79%", "1.9 L", "비"],
                vec!["12.22", "21.6", "15.5", "81%", "1.8 L", "비"],
            ],
            marked: 8,
        },
        "12월 지출.xlsx" => Inside::Rows {
            head: vec!["날짜", "품목", "금액", "결제", "모은 곳", "적은 말"],
            rows: vec![
                vec!["12.03", "모종 포트", "18,000", "카드", "온실", ""],
                vec!["12.08", "지지 끈", "7,400", "카드", "온실", ""],
                vec!["12.11", "온습도계", "32,000", "카드", "장비", "보증 1년"],
                vec!["12.19", "인쇄 시안", "45,000", "이체", "안내서", ""],
                vec!["12.20", "택배", "4,000", "현금", "안내서", ""],
                vec!["", "합계", "106,400", "", "", ""],
            ],
            marked: 5,
        },
        "12월 세미나.pptx" => Inside::Slides(
            vec![
                ("겨울 온실의 하루", photo("오후의 온실.jpg")),
                ("토마토가 익는 차례", photo("익어 가는 화방.jpg")),
                ("기록하는 방법", photo("토마토 잎.jpg")),
                ("다음 주 할 일", photo("어린 모종.jpg")),
            ],
            "발표할 때 읽을 말. 줄기에 가까운 열매부터 보여 주고 사진을 넘깁니다.",
        ),
        "plot_day.py" => Inside::Lines(
            [
                "import pandas as pd",
                "",
                "log = pd.read_excel(\"12월 온실 기록.xlsx\")",
                "day = log.groupby(\"날짜\").mean()",
                "",
                "ax = day.plot(y=[\"낮 기온\", \"밤 기온\"])",
                "ax.set_ylabel(\"기온 (°C)\")",
                "ax.figure.savefig(\"12월 기온.png\")",
            ]
            .map(str::to_owned)
            .to_vec(),
        ),
        "겨울 온실에 빛을 들이는 법" => Inside::Blocks(vec![
            Block::Title("겨울 온실에 빛을 들이는 법"),
            Block::Note("읽는 데 6분"),
            Block::Photo(photo("오후의 온실.jpg")),
            Block::Text("해가 낮은 계절에는 아침 두 시간이 하루를 정합니다. 유리에 맺힌 물기를 먼저 닦고 커튼을 천천히 엽니다."),
        ]),
        "주문 내역" => Inside::Blocks(vec![
            Block::Title("12월 주문"),
            Block::Pair("모종 포트 50개", "18,000원"),
            Block::Pair("지지 끈 두 묶음", "7,400원"),
            Block::Pair("온습도계", "32,000원"),
            Block::Pair("인쇄 시안 비용", "45,000원"),
        ]),
        _ if face.kind == Kind::Folder => Inside::Columns(columns()),
        _ if face.kind == Kind::Notes => Inside::Tasks(vec![
            ("표지에 쓸 사진 다시 고르기", false),
            ("3장 그림 번호 맞추기", true),
            ("인쇄소에 종이 두께 묻기", false),
        ]),
        _ => Inside::Unknown,
    })
}

/// The colours count along [Tone::ALL](tsuta_ui::emblems::Tone::ALL).
fn columns() -> Vec<Column> {
    let folders = |width, chosen, entries: &[(&str, usize)]| Column {
        width,
        chosen: Some(chosen),
        entries: entries.iter().map(|(name, tone)| ((*name).to_owned(), true, *tone)).collect(),
    };
    let files =
        ["익어 가는 화방.jpg", "수확한 열매.jpg", "첫 화방 개화.jpg", "토마토 잎.jpg", "오후의 온실.jpg", "어린 모종.jpg"];
    vec![
        folders(
            204.0,
            0,
            &[
                ("토마토 안내서", 7),
                ("온실 센서", 0),
                ("실험 노트", 3),
                ("연구 자료", 1),
                ("참고 문헌", 4),
                ("세미나", 6),
                ("사진 보관함", 5),
                ("홈페이지", 2),
            ],
        ),
        folders(176.0, 1, &[("원고", 2), ("사진", 3), ("관찰 일지", 7), ("데이터", 0), ("그림", 6), ("참고 자료", 4)]),
        folders(176.0, 2, &[("꽃", 5), ("모종", 1), ("관찰 기록", 7), ("잎", 0), ("온실", 3), ("수확", 6)]),
        Column { width: 222.0, chosen: Some(0), entries: files.map(|name| (name.to_owned(), false, 0)).to_vec() },
    ]
}
