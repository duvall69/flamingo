//! Glass behind the page: Windows blurs what is behind the window, within the
//! round shapes the page draws. The page stays opaque where this fails.
use std::cell::RefCell;
use windows::{
    System::DispatcherQueueController,
    UI::Composition::{Compositor, ContainerVisual, Desktop::DesktopWindowTarget},
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
        System::WinRT::{
            Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
            DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
        },
    },
    core::{Interface, Result},
};
use windows_numerics::{Vector2, Vector3};

/// Left, top, right, bottom and radius, in the window's physical pixels.
pub(crate) type Shape = [f32; 5];

/// Everything Windows needs to keep alive while the window is open.
struct Glass {
    window: isize,
    compositor: Compositor,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    _queue: Option<DispatcherQueueController>,
}

thread_local! {
    static GLASS: RefCell<Option<Glass>> = const { RefCell::new(None) };
}

fn start(hwnd: HWND) -> Result<Glass> {
    // SAFETY: called on the window's own thread, with a live window. The queue
    // fails where the thread has one already, which serves as well.
    unsafe {
        let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })
        .ok();
        let on = 1u32;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), 4)?;
        let compositor = Compositor::new()?;
        let target = compositor
            .cast::<ICompositorDesktopInterop>()?
            .CreateDesktopWindowTarget(hwnd, false)?;
        let root = compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        Ok(Glass { window: hwnd.0 as isize, compositor, root, _target: target, _queue: queue })
    }
}

/// Puts the glass behind `shapes` and nowhere else.
pub(crate) fn set(hwnd: HWND, shapes: &[Shape]) -> Result<()> {
    GLASS.with_borrow_mut(|glass| {
        if glass.as_ref().is_none_or(|g| g.window != hwnd.0 as isize) {
            *glass = Some(start(hwnd)?);
        }
        let Some(Glass { compositor, root, .. }) = glass else { return Ok(()) };
        let children = root.Children()?;
        children.RemoveAll()?;
        for &[left, top, right, bottom, radius] in shapes {
            let (width, height) = ((right - left).max(0.0), (bottom - top).max(0.0));
            let pane = compositor.CreateSpriteVisual()?;
            pane.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
            pane.SetOffset(Vector3 { X: left, Y: top, Z: 0.0 })?;
            pane.SetSize(Vector2 { X: width, Y: height })?;
            let round = Vector2 { X: radius, Y: radius };
            pane.SetClip(&compositor.CreateRectangleClipWithSidesAndRadius(
                0.0, 0.0, width, height, round, round, round, round,
            )?)?;
            children.InsertAtTop(&pane)?;
        }
        Ok(())
    })
}

/// Windows has a switch for see-through surfaces. With it off there is no glass.
fn allowed() -> bool {
    use windows::{
        Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        core::w,
    };
    let (mut on, mut size) = (1u32, 4u32);
    // SAFETY: `on` is the four bytes that the size says.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut on).cast()),
            Some(&raw mut size),
        )
    };
    status.is_err() || on != 0
}

/// The page tells where its round shapes are, and learns whether there is glass behind them.
#[tauri::command]
pub(crate) async fn window_glass(window: tauri::Window, shapes: Vec<Shape>) -> bool {
    let (tell, told) = std::sync::mpsc::sync_channel(1);
    let on = window.clone();
    let sent = window.run_on_main_thread(move || {
        let shapes = if allowed() { shapes } else { Vec::new() };
        let done = on.hwnd().is_ok_and(|hwnd| set(HWND(hwnd.0), &shapes).is_ok());
        let _ = tell.send(done && !shapes.is_empty());
    });
    sent.is_ok() && told.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(false)
}
