//! Core Audio callbacks store volume changes and wake the UI thread without polling.

mod header_indicator;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};

use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole,
            Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl},
            IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eMultimedia,
            eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::{PCWSTR, Result, implement},
};

use self::header_indicator::{HeaderIndicator, INDICATOR_MILLISECONDS, INDICATOR_TIMER};
use super::level_drag::{LevelPointer, closes_open_notch};
use crate::{
    activity::{Activity, FLASH_TIMER, Flash, Presence, SystemMessage},
    gfx::{Canvas, Color, Point, Rect},
    log,
    page::{Context, Notifier, PointerEvent, TimerId},
    ui::{self, Icon, volume_icon},
};

const SHOW_MILLISECONDS: u32 = 1500;

#[derive(Default)]
struct Shared {
    level: Option<(f32, bool)>,
    default_device_changed: bool,
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    shared: Arc<Mutex<Shared>>,
    notifier: Notifier,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, notification: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        // SAFETY: Core Audio passes a valid pointer for the duration of the call.
        if let Some(data) = unsafe { notification.as_ref() } {
            if let Ok(mut shared) = self.shared.lock() {
                shared.level = Some((data.fMasterVolume, data.bMuted.as_bool()));
            }
            self.notifier.notify();
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceWatcher {
    shared: Arc<Mutex<Shared>>,
    notifier: Notifier,
}

impl IMMNotificationClient_Impl for DeviceWatcher_Impl {
    fn OnDeviceStateChanged(&self, _device: &PCWSTR, _state: DEVICE_STATE) -> Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _device: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _device: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _device: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            if let Ok(mut shared) = self.shared.lock() {
                shared.default_device_changed = true;
            }
            self.notifier.notify();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _device: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

struct Listener {
    enumerator: IMMDeviceEnumerator,
    device_watcher: IMMNotificationClient,
    endpoint: Option<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)>,
}

pub struct VolumeActivity {
    shared: Arc<Mutex<Shared>>,
    listener: Option<Listener>,
    notifier: Option<Notifier>,
    volume: f32,
    /// Whether the endpoint has given a level, so the flyout has something to show again.
    has_level: bool,
    /// The level last sent to the endpoint, so a drag that stays on one value does not write it again.
    last_written_level: Option<f32>,
    is_muted: bool,
    flash: Flash,
    pointer: LevelPointer,
    is_open: bool,
    header_indicator: HeaderIndicator,
}

impl VolumeActivity {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared::default())),
            listener: None,
            notifier: None,
            volume: 0.0,
            has_level: false,
            last_written_level: None,
            is_muted: false,
            flash: Flash::default(),
            pointer: LevelPointer::default(),
            is_open: false,
            header_indicator: HeaderIndicator::default(),
        }
    }

    #[cfg(test)]
    pub fn sample(volume: f32, is_muted: bool) -> Self {
        let mut activity = Self::new();
        (activity.volume, activity.is_muted, activity.flash) = (volume, is_muted, Flash::visible());
        activity.has_level = true;
        activity
    }

    fn attach(&mut self) -> Result<()> {
        let (Some(listener), Some(notifier)) = (self.listener.as_mut(), self.notifier) else { return Ok(()) };
        if let Some((endpoint, callback)) = listener.endpoint.take() {
            let _ = unsafe { endpoint.UnregisterControlChangeNotify(&callback) };
        }
        self.last_written_level = None;
        let device = unsafe { listener.enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)? };
        let endpoint: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None)? };
        // Changes are reported, but the state at the start is not.
        self.is_muted = unsafe { endpoint.GetMute() }.is_ok_and(|muted| muted.as_bool());
        if let Ok(volume) = unsafe { endpoint.GetMasterVolumeLevelScalar() } {
            self.volume = volume;
            self.has_level = true;
        }
        let callback: IAudioEndpointVolumeCallback = VolumeCallback { shared: self.shared.clone(), notifier }.into();
        unsafe { endpoint.RegisterControlChangeNotify(&callback)? };
        listener.endpoint = Some((endpoint, callback));
        Ok(())
    }

    /// The header's mark: the muted cross while the output is muted, the level's icon for a second after a change.
    fn header_icon(&self) -> Option<Icon> {
        (self.is_muted || self.header_indicator.is_visible()).then(|| volume_icon(self.volume, self.is_muted))
    }

    /// Takes the level a drag reached, so the bar's icon and value follow the pointer before Core Audio reports back.
    fn follow_drag(&mut self, level: f32) {
        self.volume = level;
        self.write_level(level);
    }

    /// Sets the exact level on the default output, and unmutes it when the level is above zero, like Windows' slider.
    fn write_level(&mut self, level: f32) {
        if self.last_written_level == Some(level) {
            return;
        }
        let Some((endpoint, _)) = self.listener.as_ref().and_then(|listener| listener.endpoint.as_ref()) else {
            return;
        };
        self.last_written_level = Some(level);
        // A null event context: our own change is told apart by the pointer winning while the drag lasts.
        if let Err(error) = unsafe { endpoint.SetMasterVolumeLevelScalar(level, std::ptr::null()) } {
            log::debug(&format!("volume: could not set the level: {error}"));
        }
        if should_unmute(level, self.is_muted) {
            if let Err(error) = unsafe { endpoint.SetMute(false, std::ptr::null()) } {
                log::debug(&format!("volume: could not unmute: {error}"));
            } else {
                self.is_muted = false;
            }
        }
    }

    /// Takes a level Core Audio reported; `None` while the pointer drags (the pointer's value wins), otherwise
    /// whether the level or the mute state differs from what was shown.
    fn accept_reported(&mut self, volume: f32, is_muted: bool) -> Option<bool> {
        if self.pointer.is_dragging() {
            return None;
        }
        let changed = volume != self.volume || is_muted != self.is_muted;
        (self.volume, self.is_muted) = (volume, is_muted);
        self.has_level = true;
        self.last_written_level = None;
        Some(changed)
    }

    /// Whether the flyout of a key pressed at the limit shows the level again: only once the endpoint gave a level.
    fn repeats_on_flyout(&self) -> bool {
        self.has_level
    }

    /// Shows the level bar for a fresh duration (one flash timer), the header icon while open, and collapses an open
    /// notch when `changed`.
    fn announce(&mut self, changed: bool, context: &mut Context) {
        self.flash.show(context, SHOW_MILLISECONDS);
        if changed && self.header_indicator.on_change(self.is_open) {
            context.set_timer(INDICATOR_TIMER, INDICATOR_MILLISECONDS);
            context.request_repaint();
        }
        if closes_open_notch(self.is_open, changed) {
            context.request_close();
        }
    }

    fn listen(&mut self, notifier: Notifier) -> Result<()> {
        let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let device_watcher: IMMNotificationClient = DeviceWatcher { shared: self.shared.clone(), notifier }.into();
        unsafe { enumerator.RegisterEndpointNotificationCallback(&device_watcher)? };
        self.notifier = Some(notifier);
        self.listener = Some(Listener { enumerator, device_watcher, endpoint: None });
        self.attach()
    }
}

impl Drop for VolumeActivity {
    fn drop(&mut self) {
        if let Some(listener) = self.listener.take() {
            if let Some((endpoint, callback)) = listener.endpoint {
                let _ = unsafe { endpoint.UnregisterControlChangeNotify(&callback) };
            }
            let _ = unsafe { listener.enumerator.UnregisterEndpointNotificationCallback(&listener.device_watcher) };
        }
    }
}

fn draw_icon(canvas: &Canvas, area: Rect, opacity: f32, icon: Icon) {
    let center = Point::new(area.center_x(), area.center_y());
    icon.draw(canvas, center, icon.size(), Color::WHITE, opacity);
}

fn value_text(volume: f32) -> String {
    format!("{}", (volume * 100.0).round() as u32)
}

/// Dragging the level above zero on a muted output unmutes it.
fn should_unmute(level: f32, is_muted: bool) -> bool {
    is_muted && level > 0.0
}

impl Activity for VolumeActivity {
    fn id(&self) -> &'static str {
        "volume"
    }

    fn presence(&self) -> Option<Presence> {
        if self.flash.is_visible() {
            Some(Presence::Transient { width: ui::LEVEL_WIDTH })
        } else {
            self.is_muted.then_some(Presence::Badge { width: Icon::VolumeMuted.size() })
        }
    }

    fn is_system_hud(&self) -> bool {
        true
    }

    fn answers_volume_keys(&self) -> bool {
        true
    }

    fn header_status_rank(&self) -> u8 {
        2
    }

    fn draw(&self, canvas: &Canvas, area: Rect, opacity: f32) {
        if self.flash.is_visible() {
            // Like Windows' own flyout, muting swaps the icon and keeps the remembered level.
            let icon = volume_icon(self.volume, self.is_muted);
            ui::draw_level(canvas, area, opacity, icon, self.volume, &value_text(self.volume));
        } else {
            draw_icon(canvas, area, opacity, Icon::VolumeMuted);
        }
    }

    fn header_status_width(&self) -> Option<f32> {
        self.header_icon().map(Icon::size)
    }

    fn draw_header_status(&self, canvas: &Canvas, area: Rect, opacity: f32) {
        if let Some(icon) = self.header_icon() {
            draw_icon(canvas, area, opacity, icon);
        }
    }

    fn on_start(&mut self, context: &mut Context) {
        if let Err(error) = self.listen(context.notifier()) {
            log::debug(&format!("volume: no audio output to listen to: {error}"));
        }
    }

    /// Only the level bar is a control; the muted badge is not.
    fn takes_pointer(&self) -> bool {
        self.flash.is_visible()
    }

    fn on_open_changed(&mut self, is_open: bool, context: &mut Context) {
        self.is_open = is_open;
        if !is_open && self.header_indicator.is_visible() {
            self.header_indicator.hide();
            context.kill_timer(INDICATOR_TIMER);
            context.request_repaint();
        }
    }

    fn on_pointer(&mut self, event: PointerEvent, area: Rect, context: &mut Context) {
        let step = self.pointer.on_pointer(event, area);
        if let Some(level) = step.level {
            self.follow_drag(level);
        }
        if step.keeps_bar_visible {
            self.flash.show(context, SHOW_MILLISECONDS);
        }
    }

    fn on_timer(&mut self, timer: TimerId, context: &mut Context) {
        if timer == INDICATOR_TIMER {
            self.header_indicator.hide();
            context.kill_timer(INDICATOR_TIMER);
            context.request_repaint();
            return;
        }
        if timer == FLASH_TIMER && self.pointer.is_dragging() {
            // A held, motionless drag keeps its bar.
            self.flash.show(context, SHOW_MILLISECONDS);
        } else {
            self.flash.on_timer(timer, context);
        }
    }

    fn on_notify(&mut self, context: &mut Context) {
        let (level, device_changed) = match self.shared.lock() {
            Ok(mut shared) => (shared.level.take(), std::mem::take(&mut shared.default_device_changed)),
            Err(_) => return,
        };
        if device_changed && let Err(error) = self.attach() {
            log::debug(&format!("volume: new default output not usable: {error}"));
        }
        if let Some((volume, is_muted)) = level
            && let Some(changed) = self.accept_reported(volume, is_muted)
        {
            self.announce(changed, context);
        }
    }

    fn on_system_message(&mut self, message: &SystemMessage, context: &mut Context) {
        if *message == SystemMessage::FlyoutShown && self.repeats_on_flyout() {
            self.announce(true, context);
        }
    }
}
