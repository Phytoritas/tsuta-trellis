//! Colours of the two glass themes.

use crate::geometry::Color;
use crate::glass::Light;
use trellis_files::api::Ink;

const fn rgb(hex: u32) -> Color {
    Color::rgb(hex)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// What the glass makes of the desktop behind it.
    pub light: Light,
    /// Tint of the glass, clearest at the sidebar and milkiest behind the file names.
    pub glass_side: Color,
    pub glass_list: Color,
    /// Opaque ground used when Windows transparency effects are off.
    pub ground: Color,
    pub sky: Color,
    pub sun: Color,
    pub rim: Color,
    pub ink: Color,
    pub ink_soft: Color,
    pub ink_faint: Color,
    pub line: Color,
    pub accent: Color,
    pub accent_soft: Color,
    /// Selected files.
    pub chosen: Color,
    pub chosen_ink: Color,
    /// Selected files of the pane that is not in use.
    pub resting: Color,
    /// Open folders and the branch between them.
    pub open: Color,
    pub hover: Color,
    pub press: Color,
    /// A switch that is off.
    pub off: Color,
    pub capsule: Color,
    pub capsule_edge: Color,
    pub side_chosen: Color,
    pub side_edge: Color,
    pub folder: Color,
    pub folder_open: Color,
    pub popup: Color,
    /// Tint of glass that floats above the window.
    pub card: Color,
    pub popup_edge: Color,
    pub sheet: Color,
    pub shadow: Color,
    pub danger: Color,
}

impl Theme {
    /// Letters on a button in the accent colour, or in the colour of a warning.
    pub fn on_accent(&self) -> Color {
        if self.dark { rgb(0x06241A) } else { rgb(0xFFFFFF) }
    }

    /// How documents are written that stand on the glass.
    pub fn page_ink(&self, width: u16) -> Ink {
        let hex = |color: Color| {
            [color.r, color.g, color.b].iter().fold(0, |sum, part| sum << 8 | (part * 255.0).round().clamp(0.0, 255.0) as u32)
        };
        let line = self.popup.mix(self.line.alpha(1.0), self.line.a * 1.7);
        let (text, soft, accent) = (hex(self.ink), hex(self.ink_soft), hex(self.accent));
        Ink { text, soft, accent, line: hex(line), ground: hex(self.popup), dark: self.dark, width }
    }
}

pub const LIGHT: Theme = Theme {
    dark: false,
    light: Light { floor: 0.77, contrast: 0.2, color: 1.05 },
    glass_side: rgb(0xF6F9F2).alpha(0.24),
    glass_list: rgb(0xFAFBF8).alpha(0.46),
    ground: rgb(0xF1F5F0),
    sky: rgb(0xA9DCF5),
    sun: rgb(0xFFE3B0),
    rim: rgb(0xFFFFFF).alpha(0.9),
    ink: rgb(0x0E1512),
    ink_soft: rgb(0x36423B),
    ink_faint: rgb(0x5A675F),
    line: rgb(0x12301F).alpha(0.09),
    accent: rgb(0x016E3D),
    accent_soft: rgb(0x016E3D).alpha(0.16),
    chosen: rgb(0x016E3D),
    chosen_ink: rgb(0xFFFFFF),
    resting: rgb(0x5F7A6C),
    open: rgb(0xB2EDB8).alpha(0.66),
    hover: rgb(0x0B3A20).alpha(0.06),
    press: rgb(0x0B3A20).alpha(0.11),
    off: rgb(0x7F9289),
    capsule: rgb(0xFFFFFF).alpha(0.3),
    capsule_edge: rgb(0xFFFFFF).alpha(0.85),
    side_chosen: rgb(0xA4D886).alpha(0.55),
    side_edge: rgb(0xFFFFFF).alpha(0.6),
    folder: rgb(0x8AC47B),
    folder_open: rgb(0x01642B),
    popup: rgb(0xFBFCFA),
    card: rgb(0xFBFDFA).alpha(0.8),
    popup_edge: rgb(0x0B3A20).alpha(0.12),
    sheet: rgb(0xFFFFFF).alpha(0.62),
    shadow: rgb(0x0A2416),
    danger: rgb(0xB3261E),
};

pub const DARK: Theme = Theme {
    dark: true,
    light: Light { floor: 0.06, contrast: 0.3, color: 0.8 },
    glass_side: rgb(0x04191F).alpha(0.36),
    glass_list: rgb(0x07222A).alpha(0.54),
    ground: rgb(0x0B2127),
    sky: rgb(0x1E6C86),
    sun: rgb(0x2C6A58),
    rim: rgb(0xC9F2EA).alpha(0.7),
    ink: rgb(0xF4FAF7),
    ink_soft: rgb(0xC3D3CC),
    ink_faint: rgb(0x9DB2A9),
    line: rgb(0xD8FFF0).alpha(0.1),
    accent: rgb(0x93E8B1),
    accent_soft: rgb(0x93E8B1).alpha(0.16),
    chosen: rgb(0x277A55),
    chosen_ink: rgb(0xFFFFFF),
    resting: rgb(0x3F5A50),
    open: rgb(0x14523C).alpha(0.78),
    hover: rgb(0xD8FFF0).alpha(0.07),
    press: rgb(0xD8FFF0).alpha(0.12),
    off: rgb(0x5E7A70),
    capsule: rgb(0xD8FFF0).alpha(0.06),
    capsule_edge: rgb(0xD8FFF0).alpha(0.26),
    side_chosen: rgb(0x6FBFA0).alpha(0.24),
    side_edge: rgb(0xD8FFF0).alpha(0.2),
    folder: rgb(0x669E80),
    folder_open: rgb(0xA6EDBD),
    popup: rgb(0x10292F),
    card: rgb(0x0F2A31).alpha(0.8),
    popup_edge: rgb(0xD8FFF0).alpha(0.16),
    sheet: rgb(0x000000).alpha(0.22),
    shadow: rgb(0x000000),
    danger: rgb(0xFF9C92),
};
