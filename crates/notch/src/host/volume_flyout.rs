//! Keeps Windows' own volume and brightness flyout from drawing, so the notch's activities are the only ones.
//! The flyout window gets an empty region, which Explorer never touches, so a show draws nothing. Hiding the window after
//! Explorer showed it leaves a frame on screen; the region is put back when the notch exits or the setting goes off.

mod hook_thread;
mod identity;
mod presses;

use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
    time::Instant,
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        Graphics::Gdi::{
            CreateRectRgn, DeleteObject, GetMonitorInfoW, GetWindowRgn, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromWindow, NULLREGION, SetWindowRgn,
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP},
            WindowsAndMessaging::{
                EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW, FindWindowExW, GWL_EXSTYLE, GetShellWindow, GetWindowLongW,
                GetWindowRect, GetWindowTextLengthW, GetWindowThreadProcessId, OBJID_WINDOW, PostMessageW, SW_HIDE,
                ShowWindow, WINEVENT_OUTOFCONTEXT, WM_APP,
            },
        },
    },
    core::{HSTRING, PCWSTR},
};

use super::screen_mode::Bounds;
use crate::{log, platform::window_info};
use hook_thread::Command;
use identity::{FLYOUT_CLASS, WindowFacts, is_volume_flyout};
use presses::{FlyoutEvent, is_new_press};

pub(super) const SETTING_KEY: &str = "notch.hide_windows_volume_popup";
/// Posted to the notch window at every key press the concealed flyout answers; `WPARAM` is 1 while a volume key is
/// down, so one system HUD shows its level.
pub(super) const WM_FLYOUT_SHOWN: u32 = WM_APP + 33;

/// On until the user switches it off.
pub(super) fn wants_hidden(settings: &store::Settings) -> bool {
    settings.get_bool(SETTING_KEY, true)
}

static IS_ON: AtomicBool = AtomicBool::new(false);
static SHOW_HOOK: AtomicIsize = AtomicIsize::new(0);
static FLYOUT_WINDOW: AtomicIsize = AtomicIsize::new(0);
/// The thread the hook listens to; 0 while it listens to all of Explorer, looking for the flyout.
static HOOKED_THREAD: AtomicU32 = AtomicU32::new(0);
/// The notch window that hears of each flyout show; 0 until the window exists.
static NOTCH_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Names the window `WM_FLYOUT_SHOWN` goes to.
pub(super) fn report_shows_to(window: HWND) {
    NOTCH_WINDOW.store(window.0 as isize, Ordering::Relaxed);
}

pub(super) fn is_hidden() -> bool {
    IS_ON.load(Ordering::Relaxed)
}

pub(super) fn set_hidden(is_hidden: bool) {
    if IS_ON.swap(is_hidden, Ordering::Relaxed) == is_hidden {
        return;
    }
    hook_thread::send(if is_hidden { Command::Follow } else { Command::StopHiding });
}

/// Explorer restarted (`TaskbarCreated`): its old flyout and thread are gone.
pub(super) fn explorer_restarted() {
    if is_hidden() {
        hook_thread::send(Command::FollowNewExplorer);
    }
}

// The functions below run on the hook thread, which also owns the hook: UnhookWinEvent must come from its thread.

fn stop_hiding() {
    unhook();
    release();
    FLYOUT_WINDOW.store(0, Ordering::Relaxed);
}

/// Puts the flyout's own shape back, from any thread; the notch is leaving or the setting went off.
pub(super) fn release() {
    match FLYOUT_WINDOW.load(Ordering::Relaxed) {
        0 => release_left_behind(),
        flyout => reveal(HWND(flyout as *mut _)),
    }
}

/// A notch that was ended by force leaves the flyout's empty region on Explorer's window; the next start puts it back.
pub(super) fn release_left_behind() {
    let shell = unsafe { GetShellWindow() };
    if shell.is_invalid() {
        return;
    }
    let mut explorer_process = 0;
    unsafe { GetWindowThreadProcessId(shell, Some(&mut explorer_process)) };
    if let Some(flyout) = find_flyout(explorer_process)
        && has_empty_region(flyout)
    {
        log::debug("volume flyout: putting back a flyout an earlier notch left concealed");
        reveal(flyout);
    }
}

/// At exit: a newer notch that replaced this one keeps the flyout concealed.
pub(super) fn release_at_exit(own_window: HWND) {
    if super::notification_banners::is_another_notch_running(own_window) {
        log::debug("volume flyout: a newer notch runs; leaving the flyout to it");
        return;
    }
    release();
}

fn follow_new_explorer() {
    FLYOUT_WINDOW.store(0, Ordering::Relaxed);
    follow_explorer();
}

fn follow_explorer() {
    unhook();
    let shell = unsafe { GetShellWindow() };
    if shell.is_invalid() {
        log::debug("volume flyout: Explorer is not running; waiting for TaskbarCreated");
        return;
    }
    let mut explorer_process = 0;
    unsafe { GetWindowThreadProcessId(shell, Some(&mut explorer_process)) };
    match find_flyout(explorer_process) {
        Some(flyout) => adopt(flyout),
        // Explorer creates the flyout at the first volume change; until then every Explorer show is checked.
        None => hook(explorer_process, 0),
    }
}

fn find_flyout(explorer_process: u32) -> Option<HWND> {
    let class = HSTRING::from(FLYOUT_CLASS);
    let mut after = None;
    while let Ok(window) = unsafe { FindWindowExW(None, after, &class, PCWSTR::null()) } {
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        if process == explorer_process && is_flyout(window) {
            return Some(window);
        }
        after = Some(window);
    }
    None
}

/// Listens only to the flyout's own thread, which shows nothing else, and conceals the flyout at once.
fn adopt(flyout: HWND) {
    FLYOUT_WINDOW.store(flyout.0 as isize, Ordering::Relaxed);
    let mut process = 0;
    let thread = unsafe { GetWindowThreadProcessId(flyout, Some(&mut process)) };
    if thread != HOOKED_THREAD.load(Ordering::Relaxed) || SHOW_HOOK.load(Ordering::Relaxed) == 0 {
        unhook();
        hook(process, thread);
    }
    log::debug(&format!("volume flyout: concealing window {:?} on thread {thread}", flyout.0));
    conceal(flyout);
}

/// Across all of Explorer the hook hears shows only; on the flyout's own thread, which raises events only at a key
/// press, it also hears the reorder each press raises (and the one hide per show, which it ignores).
fn hooked_events(thread: u32) -> (u32, u32) {
    match thread {
        0 => (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
        _ => (EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER),
    }
}

fn hook(process: u32, thread: u32) {
    let (first_event, last_event) = hooked_events(thread);
    let hook = unsafe {
        SetWinEventHook(first_event, last_event, None, Some(on_show), process, thread, WINEVENT_OUTOFCONTEXT)
    };
    if hook.is_invalid() {
        log::debug("could not hook the volume flyout");
    }
    SHOW_HOOK.store(hook.0 as isize, Ordering::Relaxed);
    HOOKED_THREAD.store(thread, Ordering::Relaxed);
}

fn unhook() {
    let previous = SHOW_HOOK.swap(0, Ordering::Relaxed);
    HOOKED_THREAD.store(0, Ordering::Relaxed);
    if previous != 0 && !unsafe { UnhookWinEvent(HWINEVENTHOOK(previous as *mut _)) }.as_bool() {
        log::debug("could not unhook the volume flyout");
    }
}

fn hide(flyout: HWND) {
    // Explorer shows the flyout again at the next volume change; hiding it is never remembered.
    let _ = unsafe { ShowWindow(flyout, SW_HIDE) };
}

fn has_empty_region(window: HWND) -> bool {
    let probe = unsafe { CreateRectRgn(0, 0, 1, 1) };
    let kind = unsafe { GetWindowRgn(window, probe) };
    let _ = unsafe { DeleteObject(probe.into()) };
    kind == NULLREGION
}

/// An empty region draws nothing however often Explorer shows the window; hiding after the show would leave a frame.
fn conceal(window: HWND) {
    if has_empty_region(window) {
        return;
    }
    let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
    // Windows owns the region once it accepts it.
    if unsafe { SetWindowRgn(window, Some(region), true) } == 0 {
        let _ = unsafe { DeleteObject(region.into()) };
        log::debug("could not empty the volume flyout's region; hiding it after each show instead");
        hide(window);
    }
}

fn reveal(window: HWND) {
    if has_empty_region(window) {
        unsafe { SetWindowRgn(window, None, true) };
    }
}

thread_local! {
    /// The last press reported, so the reorder that comes with a show is not a second press; hook thread only.
    static LAST_PRESS: Cell<Option<(FlyoutEvent, Instant)>> = const { Cell::new(None) };
}

unsafe extern "system" fn on_show(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _event_time: u32,
) {
    if !is_hidden() {
        return;
    }
    let flyout_event = if event == EVENT_OBJECT_SHOW && object == OBJID_WINDOW.0 {
        if window.0 as isize == FLYOUT_WINDOW.load(Ordering::Relaxed) {
            conceal(window);
        } else if is_flyout(window) {
            // The first show after start, or a flyout Explorer created again.
            adopt(window);
        } else {
            return;
        }
        FlyoutEvent::Shown
    } else if event == EVENT_OBJECT_REORDER && HOOKED_THREAD.load(Ordering::Relaxed) != 0 {
        // Raised on the desktop window, not the flyout, but only the flyout's thread is hooked for it.
        FlyoutEvent::Reordered
    } else {
        return;
    };
    let now = Instant::now();
    let previous = LAST_PRESS.get().map(|(previous_event, at)| (previous_event, now.duration_since(at)));
    if is_new_press(flyout_event, previous) {
        LAST_PRESS.set(Some((flyout_event, now)));
        report_press();
    }
}

/// Read on the hook thread, a few milliseconds after the press: a key a driver injects as down and up at once
/// already reads as up, so this is a hint, not proof.
fn is_volume_key_down() -> bool {
    [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE]
        .into_iter()
        .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
}

/// Explorer answers a key even when it cannot change the level (volume up at 100 %), which no level watcher
/// reports; one message per press, never merged, so every press reaches one system HUD.
fn report_press() {
    let notch_window = NOTCH_WINDOW.load(Ordering::Relaxed);
    if notch_window == 0 {
        return;
    }
    let volume_key = WPARAM(usize::from(is_volume_key_down()));
    if let Err(error) =
        unsafe { PostMessageW(Some(HWND(notch_window as *mut _)), WM_FLYOUT_SHOWN, volume_key, LPARAM(0)) }
    {
        log::debug(&format!("could not tell the notch the volume flyout showed: {error}"));
    }
}

fn is_flyout(window: HWND) -> bool {
    let class_name = window_info::class_name(window);
    if class_name != FLYOUT_CLASS {
        return false;
    }
    let (Some(window_bounds), Some(monitor)) = (window_bounds(window), monitor_bounds(window)) else {
        return false;
    };
    is_volume_flyout(&WindowFacts {
        class_name: &class_name,
        has_title: unsafe { GetWindowTextLengthW(window) } > 0,
        extended_style: unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32,
        window: window_bounds,
        monitor,
    })
}

fn window_bounds(window: HWND) -> Option<Bounds> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(window, &mut rect) }.ok()?;
    Some(Bounds { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom })
}

fn monitor_bounds(window: HWND) -> Option<Bounds> {
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return None;
    }
    let area = info.rcMonitor;
    Some(Bounds { left: area.left, top: area.top, right: area.right, bottom: area.bottom })
}

#[cfg(test)]
mod default_tests {
    use super::*;

    fn settings_with(name: &str, text: Option<&str>) -> store::Settings {
        let path = std::env::temp_dir().join(format!("notch-{name}-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        if let Some(text) = text {
            std::fs::write(&path, text).unwrap();
        }
        let settings = store::Settings::at(Some(path.clone()));
        let _ = std::fs::remove_file(&path);
        settings
    }

    #[test]
    fn an_unset_key_hides_the_popup() {
        assert!(wants_hidden(&settings_with("volume_flyout-unset", None)));
    }

    #[test]
    fn an_explicit_off_shows_the_popup() {
        assert!(!wants_hidden(&settings_with("volume_flyout-off", Some("notch.hide_windows_volume_popup=off\n"))));
    }

    #[test]
    fn an_explicit_false_shows_the_popup() {
        assert!(!wants_hidden(&settings_with("volume_flyout-false", Some("notch.hide_windows_volume_popup=false\n"))));
    }
}

#[cfg(test)]
mod hook_range_tests {
    use super::*;

    #[test]
    fn listening_to_all_of_explorer_hears_only_shows() {
        assert_eq!(hooked_events(0), (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW));
    }

    #[test]
    fn listening_to_the_flyout_thread_hears_shows_through_the_reorder_of_each_press() {
        assert_eq!(hooked_events(16656), (EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER));
    }
}

#[cfg(test)]
mod region_tests {
    use super::*;
    use windows::{
        Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP},
        core::w,
    };

    fn own_window() -> HWND {
        unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("flyout stand-in"),
                WS_POPUP,
                0,
                0,
                200,
                60,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap()
    }

    #[test]
    fn concealing_a_window_leaves_it_with_an_empty_region_and_revealing_puts_its_shape_back() {
        let window = own_window();
        assert!(!has_empty_region(window));
        conceal(window);
        assert!(has_empty_region(window));
        reveal(window);
        assert!(!has_empty_region(window));
        let _ = unsafe { DestroyWindow(window) };
    }

    #[test]
    fn concealing_twice_and_revealing_a_window_that_was_never_concealed_change_nothing() {
        let window = own_window();
        reveal(window);
        assert!(!has_empty_region(window));
        conceal(window);
        conceal(window);
        assert!(has_empty_region(window));
        let _ = unsafe { DestroyWindow(window) };
    }
}
