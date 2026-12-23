/// Premultiplied BGRA, 4 bytes per pixel, rows without padding, already turned upright.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    #[serde(with = "serde_bytes")]
    pub pixels: Vec<u8>,
}
/// How texts without pages of their own are written. Colors are encoded as 0xRRGGBB.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ink {
    pub text: u32,
    pub soft: u32,
    pub accent: u32,
    pub line: u32,
    pub ground: u32,
    pub dark: bool,
    /// From the left edge to the right one, in points.
    pub width: u16,
}
impl Default for Ink {
    fn default() -> Self {
        Self {
            text: 0x202124,
            soft: 0x676c76,
            accent: 0x2063b1,
            line: 0xd6d9df,
            ground: 0xffffff,
            dark: false,
            width: 500,
        }
    }
}
/// A worksheet or archive listing. The first row names columns if heading is true.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    pub heading: bool,
    pub truncated: bool,
}
/// One opened document. It stays on one thread.
pub trait Document {
    fn sizes(&self) -> &[(f32, f32)];
    /// Finds more pages for about 10 ms. False when all are known.
    fn more(&mut self) -> bool;
    fn paper(&self) -> bool;
    fn draw(&mut self, page: usize, width: u32) -> Option<Picture>;
    /// All text in reading order with its zero-based page. Stop when found returns false.
    fn text(&mut self, found: &mut dyn FnMut(usize, &str) -> bool);
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Locked,
    Broken,
    Unsupported,
}
