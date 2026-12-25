//! What stands in the windows of the approved pictures. Those files do not exist, so nobody could look into them.

use super::faces::{Block, Column, Face, Inside, Kind};
use crate::demo::{self, TRELLIS, names};
use crate::words::either;
use std::path::{Path, PathBuf};
use trellis_files::api::{FileTime, ThumbnailKey};

/// Whether a path belongs to the pictures.
pub fn holds(path: &Path) -> bool {
    path.starts_with(demo::folder())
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
            [names::truss(), names::harvest(), names::flower(), names::leaf(), names::row(), names::seedlings()]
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
        name if name == names::draft() => Inside::Blocks(vec![
            Block::Small(either("3장", "Chapter 3")),
            Block::Title(either("익어 가는 차례", "Which tomatoes ripen first?")),
            Block::Text(either(
                "토마토 한 화방의 열매는 한꺼번에 붉어지지 않습니다. 줄기에 가까운 꽃이 먼저 피고, 먼저 핀 꽃이 먼저 열매가 되어 차례로 익습니다.",
                "Look along a truss. The flowers nearest the stem open first. Their fruit turns red while the tomatoes at the tip are still green.",
            )),
            Block::Photo(photo(names::truss())),
            Block::Note(either("그림 7. 줄기 쪽부터 익어 가는 화방", "Figure 7. The first blush of red near the stem")),
            Block::Text(either(
                "열매 끝에 붉은 기가 돌면 아침마다 같은 자리에서 사진을 남겨 둡니다. 며칠 치를 나란히 놓으면 색이 번지는 방향이 한눈에 보입니다.",
                "When the first hint of red appears, take a photo from the same spot each morning. Lay the pictures side by side to see how the color spreads.",
            )),
            Block::Text(either(
                "수확은 이른 아침에 시작하고, 꼭지를 살짝 꺾어 떼어 냅니다.",
                "Pick early in the morning. A gentle twist is enough.",
            )),
        ]),
        name if name == names::records() => Inside::Rows {
            head: vec![
                either("날짜", "Date"),
                either("낮 기온", "Day"),
                either("밤 기온", "Night"),
                either("습도", "Humidity"),
                either("물 준 양", "Water"),
                either("적은 말", "Notes"),
            ],
            rows: vec![
                vec!["12.12", "23.4", "16.1", "72%", "2.3 L", either("맑음", "Clear")],
                vec!["12.13", "22.8", "15.9", "74%", "2.2 L", ""],
                vec!["12.14", "24.1", "16.2", "71%", "2.4 L", either("맑음", "Clear")],
                vec!["12.15", "23.6", "16", "73%", "2.3 L", either("첫 화방 착색", "First blush")],
                vec!["12.16", "21.9", "15.8", "78%", "1.9 L", either("흐림", "Cloudy")],
                vec!["12.17", "22.4", "15.9", "76%", "2.0 L", ""],
                vec!["12.18", "24.8", "16.4", "69%", "2.6 L", either("맑음", "Clear")],
                vec!["12.19", "25.2", "16.7", "67%", "2.7 L", either("환기 두 번", "Vented twice")],
                vec!["12.20", "24.4", "", "70%", "2.5 L", ""],
                vec!["12.21", "22", "15.7", "79%", "1.9 L", either("비", "Rain")],
                vec!["12.22", "21.6", "15.5", "81%", "1.8 L", either("비", "Rain")],
            ],
            marked: 8,
        },
        name if name == names::bills() => Inside::Rows {
            head: vec![
                either("날짜", "Date"),
                either("품목", "Item"),
                either("금액", "Cost"),
                either("결제", "Paid by"),
                either("모은 곳", "Project"),
                either("적은 말", "Notes"),
            ],
            rows: vec![
                vec!["12.03", either("모종 포트", "Pots"), "18,000", either("카드", "Card"), names::house(), ""],
                vec!["12.08", either("지지 끈", "Twine"), "7,400", either("카드", "Card"), names::house(), ""],
                vec![
                    "12.11",
                    either("온습도계", "Sensor"),
                    "32,000",
                    either("카드", "Card"),
                    either("장비", "Equipment"),
                    either("보증 1년", "1 year cover"),
                ],
                vec!["12.19", either("인쇄 시안", "Proof"), "45,000", either("이체", "Transfer"), either("안내서", "Guide"), ""],
                vec!["12.20", either("택배", "Shipping"), "4,000", either("현금", "Cash"), either("안내서", "Guide"), ""],
                vec!["", either("합계", "Total"), "106,400", "", "", ""],
            ],
            marked: 5,
        },
        name if name == names::slides() => Inside::Slides(
            vec![
                (either("겨울 온실의 하루", "A winter day under glass"), photo(names::row())),
                (either("토마토가 익는 차례", "The first tomatoes to ripen"), photo(names::truss())),
                (either("기록하는 방법", "Keeping a log"), photo(names::leaf())),
                (either("다음 주 할 일", "Next week"), photo(names::seedlings())),
            ],
            either(
                "발표할 때 읽을 말. 줄기에 가까운 열매부터 보여 주고 사진을 넘깁니다.",
                "Point out the tomatoes closest to the stem before moving to the next slide.",
            ),
        ),
        "plot_day.py" => Inside::Lines(
            [
                "import pandas as pd",
                "",
                either("log = pd.read_excel(\"12월 온실 기록.xlsx\")", "log = pd.read_excel(\"Harvest log.xlsx\")"),
                either("day = log.groupby(\"날짜\").mean()", "day = log.groupby(\"Date\").mean(numeric_only=True)"),
                "",
                either("ax = day.plot(y=[\"낮 기온\", \"밤 기온\"])", "ax = day.plot(y=[\"Day\", \"Night\"])"),
                either("ax.set_ylabel(\"기온 (°C)\")", "ax.set_ylabel(\"Temperature (°C)\")"),
                either("ax.figure.savefig(\"12월 기온.png\")", "ax.figure.savefig(\"Temperature chart.png\")"),
            ]
            .map(str::to_owned)
            .to_vec(),
        ),
        name if name == names::light() => Inside::Blocks(vec![
            Block::Title(names::light()),
            Block::Note(either("읽는 데 6분", "6 min read")),
            Block::Photo(photo(names::row())),
            Block::Text(either(
                "해가 낮은 계절에는 아침 두 시간이 하루를 정합니다. 유리에 맺힌 물기를 먼저 닦고 커튼을 천천히 엽니다.",
                "In winter the first two hours of daylight count. Wipe the mist off the glass, then open the curtains slowly.",
            )),
        ]),
        name if name == names::orders() => Inside::Blocks(vec![
            Block::Title(either("12월 주문", "December orders")),
            Block::Pair(either("모종 포트 50개", "50 seed pots"), either("18,000원", "₩18,000")),
            Block::Pair(either("지지 끈 두 묶음", "Two rolls of twine"), either("7,400원", "₩7,400")),
            Block::Pair(either("온습도계", "Sensor"), either("32,000원", "₩32,000")),
            Block::Pair(either("인쇄 시안 비용", "Print proof"), either("45,000원", "₩45,000")),
        ]),
        _ if face.kind == Kind::Folder => Inside::Columns(columns()),
        _ if face.kind == Kind::Notes => Inside::Tasks(vec![
            (either("표지에 쓸 사진 다시 고르기", "Try another cover photo"), false),
            (names::figures(), true),
            (names::paper(), false),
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
    let files = [names::truss(), names::harvest(), names::flower(), names::leaf(), names::row(), names::seedlings()];
    vec![
        folders(
            204.0,
            0,
            &[
                (names::guide(), 7),
                (either("온실 센서", "Greenhouse Sensors"), 0),
                (either("실험 노트", "Lab book"), 3),
                (either("연구 자료", "Research"), 1),
                (either("참고 문헌", "Reading"), 4),
                (names::seminar(), 6),
                (either("사진 보관함", "Archive"), 5),
                (either("홈페이지", "Website"), 2),
            ],
        ),
        folders(
            176.0,
            1,
            &[
                (either("원고", "Chapters"), 2),
                (names::photos(), 3),
                (either("관찰 일지", "Diary"), 7),
                (either("데이터", "Data"), 0),
                (either("그림", "Figures"), 6),
                (either("참고 자료", "Sources"), 4),
            ],
        ),
        folders(
            176.0,
            2,
            &[
                (either("꽃", "Flowers"), 5),
                (either("모종", "Seedlings"), 1),
                (names::logbook(), 7),
                (either("잎", "Leaves"), 0),
                (names::house(), 3),
                (either("수확", "Harvest"), 6),
            ],
        ),
        Column { width: 222.0, chosen: Some(0), entries: files.map(|name| (name.to_owned(), false, 0)).to_vec() },
    ]
}
