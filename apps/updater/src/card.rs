//! The updater's window: a card in the launcher's colours, light or dark as Windows is, drawn with GDI+.

use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, GetDC, InvalidateRect, PAINTSTRUCT, ReleaseDC};
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB};
use windows_sys::Win32::UI::Shell::SHCreateMemStream;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_MOUSELEAVE: u32 = 0x02A3;
const ICON: &[u8] = include_bytes!("../../../desktop/launcher/src-tauri/icons/icon.png");
const REGULAR: &[u8] = include_bytes!("../../../crates/larp-overlay/assets/Regular.ttf");
const BOLD: &[u8] = include_bytes!("../../../crates/larp-overlay/assets/Bold.ttf");

/// What the window says. `path` stands in a field of its own; with `no` there are two buttons.
pub struct Card<'a> {
    pub title: &'a str,
    pub text: &'a str,
    pub path: Option<&'a str>,
    pub yes: &'a str,
    pub no: Option<&'a str>,
    pub wrong: bool,
}

/// The launcher's tokens (`desktop/launcher/src/palette.ts`), as 0xAARRGGBB.
struct Colours {
    top: u32,
    base: u32,
    field: u32,
    hover: u32,
    border: u32,
    text: u32,
    muted: u32,
    accent: u32,
    accent_hover: u32,
    accent_text: u32,
    danger: u32,
}

const LIGHT: Colours = Colours {
    top: 0xFFFB_FBFD,
    base: 0xFFF3_F3F7,
    field: 0xFFE8_E6EE,
    hover: 0xFFDE_DBE7,
    border: 0xFFC6_C3D1,
    text: 0xFF2F_2F38,
    muted: 0xFF5F_5F6B,
    accent: 0xFFB9_4D66,
    accent_hover: 0xFFA6_425A,
    accent_text: 0xFFFF_FFFF,
    danger: 0xFFA8_323A,
};
const DARK: Colours = Colours {
    top: 0xFF2D_2C36,
    base: 0xFF25_242C,
    field: 0xFF35_343F,
    hover: 0xFF40_3E4B,
    border: 0xFF56_535F,
    text: 0xFFEC_EAF2,
    muted: 0xFFB0_ADBD,
    accent: 0xFFB9_4D66,
    accent_hover: 0xFFC9_5C76,
    accent_text: 0xFFFF_FFFF,
    danger: 0xFFF0_8A90,
};

const WIDTH: f32 = 480.0;
const EDGE: f32 = 28.0;
const TEXT_TOP: f32 = 130.0;
const FIELD: f32 = 38.0;
const BUTTON: [f32; 2] = [116.0, 38.0];

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn dark() -> bool {
    let (key, value) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide("AppsUseLightTheme"));
    let (mut light, mut size) = (1u32, 4u32);
    // SAFETY: the names end with a nought, and the four bytes are there for the call.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&raw mut light).cast(), &mut size) };
    light == 0
}

struct Look {
    regular: *mut GpFont,
    small: *mut GpFont,
    bold: *mut GpFont,
    brand: *mut GpFont,
    icon: *mut GpBitmap,
}

/// A font of the launcher's, or Windows' own if that cannot be had.
unsafe fn font(bytes: &'static [u8], size: f32) -> *mut GpFont {
    // SAFETY: the font's bytes live as long as the program, as GDI+ wants of a font in memory; all that is made lives as long too.
    unsafe {
        let (mut all, mut family, mut found, mut made) = (null_mut(), null_mut(), 0, null_mut());
        GdipNewPrivateFontCollection(&mut all);
        GdipPrivateAddMemoryFont(all, bytes.as_ptr().cast(), bytes.len() as i32);
        GdipGetFontCollectionFamilyList(all, 1, &mut family, &mut found);
        if found == 0 {
            GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut family);
        }
        for style in 0..4 {
            if GdipCreateFont(family, size, style, UnitPixel, &mut made) == 0 {
                break;
            }
        }
        made
    }
}

struct Window<'a> {
    card: &'a Card<'a>,
    look: Look,
    colours: &'static Colours,
    scale: f32,
    size: [f32; 2],
    /// The button under the pointer, and the one that Enter presses: 0 yes, 1 no.
    under: Option<usize>,
    chosen: usize,
    answer: bool,
}

impl Window<'_> {
    fn buttons(&self) -> usize {
        1 + usize::from(self.card.no.is_some())
    }

    /// Left and top of a button; yes is the last one.
    fn button(&self, n: usize) -> [f32; 2] {
        [self.size[0] - EDGE - BUTTON[0] - n as f32 * (BUTTON[0] + 10.0), self.size[1] - EDGE + 4.0 - BUTTON[1]]
    }

    fn at(&self, lparam: LPARAM) -> Option<usize> {
        let (x, y) = (f32::from(lparam as i16) / self.scale, f32::from((lparam >> 16) as i16) / self.scale);
        (0..self.buttons()).find(|&n| {
            let [l, t] = self.button(n);
            (l..l + BUTTON[0]).contains(&x) && (t..t + BUTTON[1]).contains(&y)
        })
    }

    fn rect(&self, [x, y, w, h]: [f32; 4]) -> RectF {
        let s = self.scale;
        RectF { X: x * s, Y: y * s, Width: w * s, Height: h * s }
    }

    unsafe fn rounded(&self, g: *mut GpGraphics, at: [f32; 4], radius: f32, fill: Option<u32>, line: Option<u32>) {
        let RectF { X: x, Y: y, Width: w, Height: h } = self.rect(at);
        let d = radius * 2.0 * self.scale;
        // SAFETY: what is made here is used and given back here.
        unsafe {
            let mut path = null_mut();
            GdipCreatePath(0, &mut path);
            GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(path);
            if let Some(colour) = fill {
                let mut brush = null_mut();
                GdipCreateSolidFill(colour, &mut brush);
                GdipFillPath(g, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
            if let Some(colour) = line {
                let mut pen = null_mut();
                GdipCreatePen1(colour, self.scale, UnitPixel, &mut pen);
                GdipDrawPath(g, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    /// `whole`: on one line and in the middle of its height, a path cut in its middle where it is too long. `centred`: in the middle of its width too.
    unsafe fn write(&self, g: *mut GpGraphics, text: &str, font: *mut GpFont, at: [f32; 4], colour: u32, whole: bool, centred: bool) {
        let (text, at) = (wide(text), self.rect(at));
        // SAFETY: as above.
        unsafe {
            let (mut brush, mut format) = (null_mut(), null_mut());
            GdipCreateSolidFill(colour, &mut brush);
            GdipCreateStringFormat(if whole { StringFormatFlagsNoWrap } else { 0 }, 0, &mut format);
            if whole {
                GdipSetStringFormatTrimming(format, StringTrimmingEllipsisPath);
                GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            }
            if centred {
                GdipSetStringFormatAlign(format, StringAlignmentCenter);
            }
            GdipDrawString(g, text.as_ptr(), -1, font, &at, format, brush.cast());
            GdipDeleteStringFormat(format);
            GdipDeleteBrush(brush.cast());
        }
    }

    unsafe fn draw(&self, g: *mut GpGraphics) {
        let (c, look, [w, h]) = (self.colours, &self.look, self.size);
        // SAFETY: as above; the fonts and the picture live as long as the window.
        unsafe {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
            GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
            let mut back = null_mut();
            let (from, to) = (PointF { X: 0.0, Y: -1.0 }, PointF { X: 0.0, Y: h * self.scale + 1.0 });
            GdipCreateLineBrush(&from, &to, c.top, c.base, 0, &mut back);
            GdipFillRectangle(g, back.cast(), 0.0, 0.0, w * self.scale, h * self.scale);
            GdipDeleteBrush(back.cast());
            let icon = self.rect([EDGE - 4.0, 20.0, 54.0, 54.0]);
            GdipDrawImageRect(g, look.icon.cast(), icon.X, icon.Y, icon.Width, icon.Height);
            self.write(g, "Flamingo", look.brand, [EDGE + 58.0, 20.0, 260.0, 32.0], c.text, true, false);
            self.write(g, concat!("Update to ", env!("CARGO_PKG_VERSION")), look.small, [EDGE + 58.0, 50.0, 260.0, 20.0], c.muted, true, false);
            self.write(g, self.card.title, look.bold, [EDGE - 3.0, 94.0, w - 2.0 * EDGE + 6.0, 28.0], if self.card.wrong { c.danger } else { c.text }, true, false);
            let mut top = TEXT_TOP;
            if let Some(path) = self.card.path {
                self.rounded(g, [EDGE, top, w - 2.0 * EDGE, FIELD], 12.0, Some(c.field), None);
                self.write(g, path, look.small, [EDGE + 10.0, top, w - 2.0 * EDGE - 20.0, FIELD], c.text, true, false);
                top += FIELD + 14.0;
            }
            self.write(g, self.card.text, look.regular, [EDGE - 3.0, top, w - 2.0 * EDGE + 6.0, h], c.muted, false, false);
            for n in 0..self.buttons() {
                let [x, y] = self.button(n);
                let (at, over) = ([x, y, BUTTON[0], BUTTON[1]], self.under == Some(n));
                let (label, colour) = if n == 0 {
                    self.rounded(g, at, 19.0, Some(if over { c.accent_hover } else { c.accent }), None);
                    (self.card.yes, c.accent_text)
                } else {
                    self.rounded(g, at, 19.0, over.then_some(c.hover), Some(c.border));
                    (self.card.no.unwrap_or_default(), c.text)
                };
                if self.buttons() > 1 && self.chosen == n {
                    self.rounded(g, [x - 3.0, y - 3.0, BUTTON[0] + 6.0, BUTTON[1] + 6.0], 22.0, None, Some(c.accent));
                }
                self.write(g, label, look.small, at, colour, true, true);
            }
        }
    }

    /// The whole card into a picture first, so that nothing flickers.
    unsafe fn paint(&self, dc: windows_sys::Win32::Graphics::Gdi::HDC) {
        let size = self.size.map(|v| (v * self.scale).round() as i32);
        // SAFETY: as above.
        unsafe {
            let (mut picture, mut on, mut out) = (null_mut(), null_mut(), null_mut());
            const PIXELS_32_PARGB: i32 = 0x000E_200B;
            GdipCreateBitmapFromScan0(size[0], size[1], 0, PIXELS_32_PARGB, null(), &mut picture);
            GdipGetImageGraphicsContext(picture.cast(), &mut on);
            self.draw(on);
            GdipDeleteGraphics(on);
            GdipCreateFromHDC(dc, &mut out);
            GdipDrawImageRectI(out, picture.cast(), 0, 0, size[0], size[1]);
            GdipDeleteGraphics(out);
            GdipDisposeImage(picture.cast());
        }
    }
}

unsafe extern "system" fn heard(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: what `show` put there; it lives until the window is gone, and only this thread has it.
    unsafe {
        let Some(me) = (GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Window).as_mut() else { return DefWindowProcW(window, message, wparam, lparam) };
        let again = || InvalidateRect(window, null(), 0);
        let mut close = None;
        match message {
            WM_PAINT => {
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(window, &mut paint);
                me.paint(dc);
                EndPaint(window, &paint);
            }
            WM_PRINTCLIENT => me.paint(wparam as _),
            WM_ERASEBKGND => return 1,
            WM_MOUSEMOVE => {
                let now = me.at(lparam);
                if now != me.under {
                    me.under = now;
                    let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
                    TrackMouseEvent(&mut leave);
                    again();
                }
                SetCursor(LoadCursorW(null_mut(), if now.is_some() { IDC_HAND } else { IDC_ARROW }));
            }
            WM_MOUSELEAVE => {
                me.under = None;
                again();
            }
            // Held anywhere else, the card is moved.
            WM_LBUTTONDOWN if me.at(lparam).is_none() => {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                SendMessageW(window, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
            }
            WM_LBUTTONUP => close = me.at(lparam).map(|n| n == 0),
            WM_KEYDOWN => match wparam as u16 {
                VK_ESCAPE => close = Some(me.card.no.is_none()),
                VK_RETURN | VK_SPACE => close = Some(me.chosen == 0),
                VK_TAB | VK_LEFT | VK_RIGHT if me.card.no.is_some() => {
                    me.chosen ^= 1;
                    again();
                }
                _ => {}
            },
            WM_CLOSE => close = Some(me.card.no.is_none()),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        if let Some(yes) = close {
            me.answer = yes;
            DestroyWindow(window);
        }
        0
    }
}

/// Windows is to draw this program at the screen's own size. Before any window.
pub fn sharp() {
    // SAFETY: a plain call.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Shows it until it is answered; whether that was yes. `None`: there could be no window.
pub fn show(card: &Card) -> Option<bool> {
    static DRAWS: OnceLock<bool> = OnceLock::new();
    // SAFETY: a plain structure, and a place for the answer.
    let draws = *DRAWS.get_or_init(|| unsafe {
        let mut token = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..std::mem::zeroed() };
        GdiplusStartup(&mut token, &input, null_mut()) == 0
    });
    if !draws {
        return None;
    }
    // SAFETY: plain calls of Windows' with what lives here; the window is gone before `me` is.
    unsafe {
        let scale = GetDpiForSystem() as f32 / 96.0;
        let mut icon = null_mut();
        GdipCreateBitmapFromStream(SHCreateMemStream(ICON.as_ptr(), ICON.len() as u32), &mut icon);
        let look = Look { regular: font(REGULAR, 14.0 * scale), small: font(REGULAR, 13.0 * scale), bold: font(BOLD, 18.0 * scale), brand: font(BOLD, 22.0 * scale), icon };
        let mut me = Window { card, look, colours: if dark() { &DARK } else { &LIGHT }, scale, size: [WIDTH, 0.0], under: None, chosen: 0, answer: false };
        // As high as its text wants.
        let screen = GetDC(null_mut());
        let (mut g, mut format, mut took) = (null_mut(), null_mut(), std::mem::zeroed::<RectF>());
        GdipCreateFromHDC(screen, &mut g);
        GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
        GdipCreateStringFormat(0, 0, &mut format);
        let text = wide(card.text);
        GdipMeasureString(g, text.as_ptr(), -1, me.look.regular, &me.rect([0.0, 0.0, WIDTH - 2.0 * EDGE + 6.0, 600.0]), format, &mut took, null_mut(), null_mut());
        GdipDeleteStringFormat(format);
        GdipDeleteGraphics(g);
        ReleaseDC(null_mut(), screen);
        me.size[1] = (TEXT_TOP + if card.path.is_some() { FIELD + 14.0 } else { 0.0 } + took.Height / scale + 24.0 + BUTTON[1] + EDGE - 4.0).ceil();

        let (class, title) = (wide("FlamingoUpdate"), wide(concat!("Flamingo ", env!("CARGO_PKG_VERSION"), " update")));
        let module = GetModuleHandleW(null());
        let mut kind: WNDCLASSW = std::mem::zeroed();
        kind.lpfnWndProc = Some(heard);
        kind.hInstance = module;
        kind.lpszClassName = class.as_ptr();
        kind.hIcon = LoadIconW(module, 1 as _);
        kind.style = CS_DROPSHADOW;
        RegisterClassW(&kind);
        let mut room: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut room).cast(), 0);
        let size = me.size.map(|v| (v * scale).round() as i32);
        let at = [(room.left + room.right - size[0]) / 2, (room.top + room.bottom - size[1]) / 2];
        let window = CreateWindowExW(WS_EX_APPWINDOW, class.as_ptr(), title.as_ptr(), WS_POPUP, at[0], at[1], size[0], size[1], null_mut(), null_mut(), module, null());
        if window.is_null() {
            return None;
        }
        let (round, line) = (DWMWCP_ROUND, {
            let [_, r, g, b] = me.colours.border.to_be_bytes();
            u32::from_be_bytes([0, b, g, r])
        });
        DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const round).cast(), 4);
        DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR as u32, (&raw const line).cast(), 4);
        SetWindowLongPtrW(window, GWLP_USERDATA, (&raw mut me) as isize);
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
        Some(me.answer)
    }
}
