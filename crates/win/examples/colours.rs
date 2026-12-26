//! A one-shot check of Windows colours, without starting the bar.
//! cargo run -p tsuta-win --example colours -- --show
//! Use --on [--light | --dark] with the bar closed. After checking the existing windows, use --off.
//! Compare --show before and after. A setting changed in Windows while this is on should survive --off.
//! Only the bar follows new windows, focus and changes made in Windows.
//!
//! Microsoft lists [the personal settings][settings] and the [DWM and Explorer values][accent].
//! These describe storage. Windows does not promise that a registry write refreshes every app.
//! A read-only check on build 26300 found 32 bytes in AccentPalette. The low three bytes of
//! AccentColorMenu matched slot 3, and StartColorMenu matched slot 4. Both have FF in the high byte.
//! The native palette runs [Light 3 to Dark 3][shades] in RGB0 order. Preserve the extra slot.
//! On 26300, UISettings.GetColorValue matched all seven slots. [WinUI][brushes] uses Light 2
//! and Dark 1 for fills, Light 3 and Dark 2 for links, in dark and light mode respectively.
//!
//! [WM_SETTINGCHANGE][change] asks programs to reload. The bar also listens for the observed
//! [ImmersiveColorSet][section] section. [WM_DWMCOLORIZATIONCOLORCHANGED][dwm] carries ARGB.
//! A [theme file][theme] can cover wallpaper, sounds, cursors and metrics as well. The format
//! documents no silent operation limited to these colours.
//!
//! The three frame [colour attributes][frames] have a documented reset. In a separate process
//! with a hidden test window on 26300, setting them succeeded. Reading them returned E_INVALIDARG,
//! even after a successful write. The dark flag was readable. Windows can restore the default
//! colours. An app must reapply any private overrides. The app still owns its client area and backdrop.
//!
//! [settings]: https://learn.microsoft.com/windows/apps/develop/settings/settings-common#personalization---colors
//! [accent]: https://learn.microsoft.com/openspecs/windows_protocols/ms-rdperp/bc6975ee-c630-4414-ba10-04eecbb6fccc
//! [shades]: https://apache.googlesource.com/maka/+/ad3dc67f5156e39a7343135e4048ce9a915361ac/third-party/nsh/crates/nsh-platform-windows/src/system.rs
//! [brushes]: https://github.com/microsoft/microsoft-ui-xaml/blob/771c6af668646e9df50a7c9c6d31710d5e8d3f5f/dev/CommonStyles/Common_themeresources_any.xaml
//! [change]: https://learn.microsoft.com/windows/win32/winmsg/wm-settingchange
//! [section]: https://github.com/microsoft/WindowsAppSDK/issues/6890
//! [dwm]: https://learn.microsoft.com/windows/win32/dwm/wm-dwmcolorizationcolorchanged
//! [theme]: https://learn.microsoft.com/windows/win32/controls/themesfileformat-overview
//! [frames]: https://learn.microsoft.com/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute

use tsuta_win::engines::{show_colours, try_colours};
use tsuta_win::host::Only;
use tsuta_win::settings;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let options: Vec<_> = args.iter().map(String::as_str).collect();
    let dark = match &options[..] {
        ["--show"] => return show_colours(),
        ["--on"] | ["--on", "--light"] => Some(false),
        ["--on", "--dark"] => Some(true),
        ["--off"] => None,
        _ => return Err("colours --show | --on [--light | --dark] | --off".into()),
    };
    let home = settings::home();
    let _only = Only::claim(&home)?.ok_or("The bar is running")?;
    std::fs::create_dir_all(&home)?;
    let count = try_colours(&home, dark)?;
    println!("Window frames  {count}");
    show_colours()
}
