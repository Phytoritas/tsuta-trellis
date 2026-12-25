//! Sentences about archives and names. The other ones are in trellis-words.
use trellis_words::Language;

pub(crate) struct Texts {
    pub damaged: &'static str,
    pub encrypted: &'static str,
    pub unsupported: &'static str,
    pub unsafe_archive: &'static str,
    pub twice: &'static str,
    pub not_back: fn(&str) -> String,
}

static ENGLISH: Texts = Texts {
    damaged: "The archive is damaged.",
    encrypted: "The archive is protected with a password.",
    unsupported: "The archive uses a compression method that is not supported here.",
    unsafe_archive: "The archive is not safe to unpack.",
    twice: "Two items would get this name.",
    not_back: |error| format!("{error} The earlier name could not be restored."),
};

static KOREAN: Texts = Texts {
    damaged: "압축 파일이 손상되었습니다.",
    encrypted: "암호가 걸린 압축 파일입니다.",
    unsupported: "여기서 풀 수 없는 방식으로 압축한 파일입니다.",
    unsafe_archive: "안전하게 풀 수 없는 압축 파일입니다.",
    twice: "두 항목이 같은 이름을 갖게 됩니다.",
    not_back: |error| format!("{error} 원래 이름으로 되돌리지 못했습니다."),
};

pub(crate) fn texts() -> &'static Texts {
    match Language::current() {
        Language::Korean => &KOREAN,
        Language::English => &ENGLISH,
    }
}
