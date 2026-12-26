//! The visible controls, their hit areas and their tab order are one list.

use super::*;
use tsuta_agenda::{Account, KAKAO_RETURN};
use tsuta_ui::desk::BUTTON_HEIGHT;

pub(super) const HEAD: f32 = 44.;
const SPACE: f32 = 8.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Close,
    Setup(Service),
    Developer(Service),
    Copy,
    Field(Service, Field),
    Paste(Service, Field),
    Register(Service),
    Forget(Service),
    Connect(Service),
    Cancel(Service),
    Disconnect(Service),
    Show(Service, String),
    Ask(Service),
}

pub(super) enum Face {
    Title(Service, Option<bool>, &'static str),
    Paragraph(bool),
    Step(usize),
    Account,
    Field,
    Icon(Icon),
    Button(bool),
    Switch(bool, Option<[u8; 3]>),
    Address,
}

pub(super) struct Row {
    pub act: Option<Act>,
    pub label: String,
    pub face: Face,
    pub area: Rect,
}

impl Row {
    pub fn name(&self, area: Rect) -> Named {
        let name = match (&self.face, &self.act) {
            (Face::Title(_, _, status), _) => format!("{} · {status}", self.label),
            (_, Some(Act::Forget(s) | Act::Connect(s) | Act::Cancel(s) | Act::Disconnect(s) | Act::Ask(s))) => {
                format!("{} · {}", self.label, words::provider(*s))
            }
            _ => self.label.clone(),
        };
        let role = match self.face {
            Face::Title(_, Some(open), _) => Role::Entry(open),
            Face::Switch(shown, _) => Role::Switch(shown),
            Face::Field => Role::Field(String::new()),
            Face::Button(_) | Face::Icon(_) => Role::Button,
            _ => Role::Text,
        };
        Named { area, name, role }
    }
}

#[derive(Default)]
pub(super) struct Layout {
    pub rows: Vec<Row>,
    pub cards: Vec<Rect>,
    width: f32,
    dark: bool,
    pub height: f32,
}

impl Layout {
    fn line(&mut self, height: f32) -> Rect {
        let area = Rect::new(23., self.height, (self.width - 46.).max(1.), height);
        self.height += height;
        area
    }

    fn put(&mut self, act: Option<Act>, area: Rect, label: impl Into<String>, face: Face) {
        self.rows.push(Row { act, label: label.into(), area, face });
    }

    fn note(&mut self, canvas: &mut Canvas, words: &str, alert: bool) {
        let height = canvas.paragraph_height(words, (self.width - 46.).max(1.), parts::fact(self.dark));
        let line = self.line(height);
        self.put(None, line, words, Face::Paragraph(alert));
        self.height += SPACE;
    }

    fn buttons(&mut self, left: (Act, &str), right: (Act, &str), main: bool) {
        let row = self.line(BUTTON_HEIGHT);
        let half = Rect { w: (row.w - SPACE) / 2., ..row };
        self.put(Some(left.0), half, left.1, Face::Button(false));
        self.put(Some(right.0), half.moved(half.w + SPACE, 0.), right.1, Face::Button(main));
    }

    fn field(&mut self, service: Service, field: Field, label: &str) {
        let line = self.line(BUTTON_HEIGHT);
        let place = Rect { w: (line.w - BUTTON_HEIGHT - 4.).max(1.), ..line };
        self.put(Some(Act::Field(service, field)), place, label, Face::Field);
        let paste = Rect { x: line.right() - BUTTON_HEIGHT, w: BUTTON_HEIGHT, ..line };
        let action = either("붙여넣기", "Paste");
        self.put(Some(Act::Paste(service, field)), paste, format!("{action} · {label}"), Face::Icon(Icon::Paste));
        self.height += SPACE;
    }

    fn setup(&mut self, canvas: &mut Canvas, service: Service) {
        let google = service == Service::Google;
        let steps = if google {
            [
                either(
                    "Google Cloud에서 프로젝트를 만들고 Google Calendar API를 켜세요.",
                    "Create a Google Cloud project and enable the Google Calendar API.",
                ),
                either(
                    "Google 인증 플랫폼의 브랜딩에서 동의 화면을 설정하세요.",
                    "Set up the consent screen under Google Auth Platform › Branding.",
                ),
                either(
                    "외부 앱은 대상에서 앱을 게시하세요. 테스트 중에는 7일마다 다시 로그인해야 해요.",
                    "For external apps, choose Audience › Publish app. Testing requires sign-in every 7 days.",
                ),
                either(
                    "클라이언트에서 데스크톱 앱을 만들고 ID와 보안 비밀번호를 아래에 붙여넣으세요.",
                    "In Clients, create a Desktop app and paste the client ID and secret below.",
                ),
            ]
        } else {
            [
                either("카카오디벨로퍼스에서 앱을 추가하세요.", "Add an app in Kakao Developers."),
                either("카카오 로그인 › 사용 설정에서 상태를 ON으로 바꾸세요.", "Turn on Kakao Login under Enable."),
                either(
                    "앱 › 플랫폼 키 › REST API 키에서 아래 주소를 카카오 로그인 리다이렉트 URI로 등록하세요.",
                    "In App › Platform Key › REST API key, add this Kakao Login redirect URI.",
                ),
                either(
                    "카카오 로그인 › 동의항목에서 talk_calendar를 허용하고 REST API 키와 클라이언트 시크릿을 붙여넣으세요.",
                    "Allow talk_calendar in Kakao Login › Consent items. Paste the REST API key and client secret below.",
                ),
            ]
        };
        for (i, step) in steps.iter().enumerate() {
            let h = canvas.paragraph_height(step, (self.width - 71.).max(1.), parts::fact(self.dark)).max(19.);
            let area = self.line(h);
            self.put(None, area, *step, Face::Step(i + 1));
            self.height += 7.;
            if !google && i == 2 {
                let line = self.line(BUTTON_HEIGHT);
                let address = Rect { x: line.x + 25., w: line.w - 25. - BUTTON_HEIGHT, ..line };
                self.put(None, address, KAKAO_RETURN, Face::Address);
                let copy = Rect { x: address.right(), w: BUTTON_HEIGHT, ..line };
                self.put(Some(Act::Copy), copy, either("주소 복사", "Copy address"), Face::Icon(Icon::Copy));
                self.height += SPACE;
            }
        }
        if !google {
            self.note(
                canvas,
                either("승인 전에는 앱 멤버만 쓸 수 있어요.", "Only app members can connect before approval."),
                false,
            );
        }
        self.height += 4.;
        let id = if google { either("클라이언트 ID", "Client ID") } else { either("REST API 키", "REST API key") };
        let secret = if google {
            either("클라이언트 보안 비밀번호", "Client secret")
        } else {
            either("클라이언트 시크릿", "Client secret")
        };
        self.field(service, Field::Id, id);
        self.field(service, Field::Secret, secret);
        let page = if google { "Google Cloud" } else { either("카카오디벨로퍼스", "Kakao Developers") };
        self.buttons((Act::Developer(service), page), (Act::Register(service), either("키 저장", "Save keys")), true);
    }

    fn card(&mut self, pane: &Pane, canvas: &mut Canvas, s: Service, account: &Account) {
        let top = self.height;
        let setup = (!account.has_keys).then_some(pane.setup == Some(s));
        let action = setup.map(|_| Act::Setup(s));
        let title = self.line(46.).inset(-7., -0.);
        let status = match account.status {
            Status::On { .. } => either("연결됨", "Connected"),
            Status::Asking => either("로그인 대기 중", "Signing in"),
            Status::Off if account.has_keys => either("연결 준비됨", "Ready"),
            Status::Off => either("앱 설정", "Set up"),
        };
        self.put(action, title, words::provider(s), Face::Title(s, setup, status));
        if let Some(problem) = account.trouble {
            self.note(canvas, words::calendar_trouble(problem), true);
        }
        if let Some((service, message)) = pane.message
            && service == s
        {
            self.note(canvas, message, true);
        }
        match &account.status {
            Status::Off if !account.has_keys && setup == Some(true) => self.setup(canvas, s),
            Status::Off if !account.has_keys => {}
            Status::Off => {
                self.note(
                    canvas,
                    either(
                        "브라우저에서 로그인하고 캘린더 접근을 허용하세요.",
                        "Sign in and allow calendar access in your browser.",
                    ),
                    false,
                );
                let forget = if pane.confirm == Some(Act::Forget(s)) {
                    either("키 지우기", "Remove keys")
                } else {
                    either("키 다시 설정", "Reset keys")
                };
                self.buttons((Act::Forget(s), forget), (Act::Connect(s), either("연결하기", "Connect")), true);
            }
            Status::Asking => {
                self.note(canvas, either("브라우저에서 로그인을 마쳐 주세요.", "Finish signing in with your browser."), false);
                self.buttons(
                    (Act::Cancel(s), either("취소", "Cancel")),
                    (Act::Connect(s), either("다시 열기", "Open again")),
                    true,
                );
            }
            Status::On { account, calendars, heard } => {
                if !account.is_empty() {
                    let line = self.line(21.);
                    self.put(None, line, account, Face::Account);
                    self.height += 5.;
                }
                for calendar in calendars {
                    let line = self.line(34.);
                    self.put(
                        Some(Act::Show(s, calendar.id.clone())),
                        line.inset(-6., 0.),
                        crate::calendars::name(s, calendar),
                        Face::Switch(calendar.shown, calendar.colour),
                    );
                }
                self.height += 7.;
                let last = heard.map_or_else(
                    || either("첫 동기화를 기다리고 있어요", "Waiting for the first sync").to_owned(),
                    |time| {
                        let when = crate::when::moment(time);
                        format!(
                            "{}  {}  {}",
                            either("마지막 동기화", "Last sync"),
                            words::day(when.date),
                            words::clock(when.minute)
                        )
                    },
                );
                self.note(canvas, &last, false);
                let label = if pane.confirm == Some(Act::Disconnect(s)) {
                    either("연결을 끊을까요?", "Disconnect now?")
                } else {
                    either("연결 끊기", "Disconnect")
                };
                self.buttons((Act::Disconnect(s), label), (Act::Ask(s), either("지금 동기화", "Sync now")), false);
            }
        }
        self.height += if setup == Some(false) { 0. } else { 13. };
        self.cards.push(Rect::new(10., top, (self.width - 20.).max(1.), self.height - top));
        self.height += 9.;
    }

    pub fn new(pane: &Pane, state: &State, canvas: &mut Canvas, width: f32) -> Self {
        let mut layout = Self { width, dark: state.desk().theme.dark, height: 9., ..Self::default() };
        for s in Service::ALL {
            layout.card(pane, canvas, s, state.calendars.account(s));
        }
        layout
    }
}
