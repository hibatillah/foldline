# Activities

> **Reference.** Read when: you need what an activity can show (`Presence`), or what each built-in activity watches. Skip if: you are writing one; the steps are in [add an activity](../how-to/add-an-activity.md).

## What an activity can show

An activity answers `presence()` after every event, and the host does the layout:

| Presence | Looks like | Example |
| --- | --- | --- |
| `Transient { width }` | takes over the pill for a moment, then goes | volume bar, "Copied", "Charging 56%" |
| `Badge { width }` | a small mark in the group at the right edge for as long as something lasts, ordered by `header_status_rank`; a page's badge gets the pointer over its own area in `on_presence_pointer` (a press on the rain badge opens the weather page) | the timer ring, the prayer or event countdown, the muted speaker, the Caps Lock icon, the music wave |
| `Companion { slot, width }` | a mark at the fixed right end of the group for as long as something lasts: `Slot::Ring` is the battery ring, the item before the dots, `Slot::Dots` the dot column at the very end | the battery ring (`Ring`), the camera and microphone dots (`Dots`) |
| `Banner { width, height }` | opens the pill into a card, taller than the idle pill and smaller than the open notch, and draws into all of it; it has the pill to itself, so transients wait, except a system HUD's (volume, brightness): that one brings the banner down at once through `Activity::dismiss_banner` and the banner does not return Pointing at the notch does not open it while a banner shows; the pointer over the banner arrives in `on_pointer` (`on_presence_pointer` for a page), so the activity can hold it, answer a taller `presence()` with buttons, and take their clicks | a notification, the rain alert (a banner, then a countdown badge) |
| `None` | nothing | |

While snoozed (`notch.snoozed_until`), the host drops every presence whose owner answers `is_notice(presence)` true (banners by default, plus messages and page alerts), and its header mark, in `host/notch/snooze.rs` before the presences are gathered; a dropped activity banner is dismissed once, when it is first dropped, through `Activity::dismiss_banner`. A dropped notice stays hidden until `is_notice` turns false, so the end of a snooze replays nothing. Icon-only indicators answer false and keep showing, collapsed and open.

- Up to two transients show at once, side by side with a thin divider; the newest two win.
- While a transient shows, the page's collapsed content fades out and the pill resizes to the transient. Badges are
  hidden then and come back after.
- Badges shrink the room the page draws in, so the page never sits under a badge or the dots. Where each item sits
  is in [layout.md](layout.md).
- Ranks order the group in the pill and the icons in the open header; the lowest is nearest the clock, and equal ranks
  keep list order. `Activity::header_status_rank` (default 0) and `Page::header_status_rank` share one scale: music wave 0,
  Caps Lock 1, muted 2, timer 3, event 4, prayer 5, rain 6, downloads 7.
- A state that lasts and also announces itself (muted, Caps Lock) answers a `Badge` while the state is on and a `Transient`
  while its message shows; the badge is an icon alone, drawn by `draw` and `draw_header_status` alike.
- A transient that is a control (`Activity::takes_pointer`: the volume and brightness bars) takes the pointer: pointing at it does not open the notch, and a press captures the pointer so a drag goes on outside the pill. The bar stays while the pointer is on it or drags it, and ends 1.5 s after the pointer leaves or the drag ends. When volume or brightness changes while the notch is open, the notch collapses to show the bar; a pinned notch stays open.
- A system HUD (`Activity::is_system_hud`: volume and brightness) shows its transient level over a window that would hide
  the notch, while `notch.hide_windows_volume_popup` is on; the rule is in
  [host and pages](../explanation/host-and-pages.md#hiding) and the values in
  [settings keys](settings-keys.md#what-the-notch-shows-over-another-window). Its level also shows when the key is
  pressed at the limit (100 % or 0 %), where nothing changes and Windows reports nothing: the host sends
  `SystemMessage::FlyoutShown` to one of them at each key press Windows' flyout answers (which one is a guess, see
  [host and pages](../explanation/host-and-pages.md#hiding)), and the activity shows the same level again (once it has
  received one), with the same timer, banner dismissal and open-notch rule as a change.
- Companions are drawn by `draw` in the collapsed pill and in the open header, so a companion centers its drawing on the
  area it gets. A `Ring` companion is one item; all `Dots` companions share one area as wide as the widest, and each
  picks its own row. The dot column reserves no width: with no dot the rest of the group fills its place, and a dot
  appearing slides the group left. Companions are not ranked and always sit right of the badges. Only activities place companions.
- Opening the notch fades every activity out, as it does the page's collapsed content.
- `width` is in device-independent pixels. `draw` gets the exact area for it, in device pixels.

## Built-in activities

| Id | Shows | Source |
| --- | --- | --- |
| `volume` | volume bar with the level; the bar's icon follows the level, live while dragged (no wave below 10 %, one wave from 10 % to 50 %, two above 50 %, a cross while muted; `ui::volume_icon`); a crossed speaker (rank 2) in the pill group and the header while muted. While the notch is open, a level change also puts the level icon in the header for 1 s after the last change (`TimerId(1)`, one-shot, ended when the notch closes); a collapsed notch never shows it. A system HUD, like `brightness` | Core Audio endpoint volume callback; follows the default speakers; the mute state is read when listening starts. The bar is a control: drag it for an exact percent, written with `SetMasterVolumeLevelScalar` (a level above zero also unmutes) |
| `brightness` | brightness bar | power setting `GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS`; laptop panel only. The bar is a control while a panel has reported a value: dragging writes the active power plan's display brightness (the AC or DC value in use, then `PowerSetActiveScheme`), at most once per 80 ms and once more on release (`activities/brightness/power_plan.rs`) |
| `battery` | "Charging", "On battery", "Low battery" at 20 % and 10 %; between messages a 14 px ring at the right end of the group, before the dots (`Slot::Ring`): the arc is the charge, `#2f9e44` idle, `#30d158` with a solid green bolt inside it (`Ring::draw_bolt`, only while Windows reports AC power, never on battery or unknown) while charging, `#ff453a` at 20 % or less on battery; no ring on a PC without a battery | power settings for the power source and battery level; `GetSystemPowerStatus` once at start for whether a battery exists (`platform/power.rs`, true when Windows cannot say) |
| `bluetooth` | "<device> connected" with its battery when known, or "disconnected" | `ConnectionStatusChanged` of every paired device, on a thread of its own; the battery is read two seconds after a connection from the device node that reports it (`platform/bluetooth_devices.rs`, which the connected devices page reads too) |
| `device_battery` | "<device> · Low battery" with the percentage, in red, when a connected Bluetooth device falls to 20 % or 10 % (once per crossing; a lower crossing warns again, a recovery above the level re-arms it), or when a device connects already at 20 % or less; the first reading of a device at start is only a starting point. Optional: `activity.device_battery`, on by default | a WinRT `DeviceWatcher` over the Bluetooth battery nodes (`platform/bluetooth_devices.rs` has the filter and property), on a thread of its own; Windows pushes property changes into it and nothing polls. Before it announces, the device is checked with its connection status, so a stale level on a switched-off device stays quiet. Logitech receiver devices (`platform/dongle_devices`) are not included: reading them sends HID++ requests to the hardware |
| `microphone` | "Microphone on/off", then an orange dot in the lower row of the dot column at the right end (`Slot::Dots`): 6 px beside the camera's dot, 5 px when it is alone | audio sessions of the default recording device; shows that an app has the microphone open, so an app that keeps it open while you are muted (Google Meet in a browser) keeps the dot |
| `camera` | "Camera on/off", then a green 6 px dot, in the upper row of the dot column at the right end (`Slot::Dots`) | stream start and stop events in the `Microsoft-Windows-MF-FrameServer/Camera_FrameServer` event log; misses apps that bypass the Frame Server and a camera already streaming when the notch starts |
| `clipboard` | "Copied" | clipboard change message; never reads the clipboard itself (only the opt-in [Clipboard page](design-rules.md#clipboard-page) reads it, and only while it is on), skips copies that ask not to be monitored and copies the notch made itself (`platform::clipboard::is_excluded`, `is_own_write`) |
| `notifications` | a 380 DIP card with the app's own icon (the Apps folder's, else its packaged logo, else a colored letter; a failed icon lookup is tried again on a later notification of that app after 30 s, up to 5 attempts, and logged with the app id under `FOLDLINE_DEBUG`), the sender, the app name and two lines, for 5 s. The pointer on the card holds it and adds Dismiss and Open *app* under the same two lines, or Dismiss, Open and Reply (the main one) when the toast has a text `<input>` with an action tied to it by `hint-inputId`; Reply swaps the buttons for a field that holds the keyboard (`Activity::on_key`), and Enter passes the text to the app's toast activator as user input (`toast_activation::send_reply`), Escape cancels; it goes 1.5 s after the pointer leaves. Dismiss removes the toast from the Action Center; Open opens the app the way a click on Windows' banner does (see below) and removes the toast | `UserNotificationListener`: its `NotificationChanged` event names each new toast. When the process cannot subscribe, a thread of its own watches the notification folder instead: the new toast is asked for by id (`GetNotification` for the ids above the highest seen) at the first change and again once the folder is still, and the whole list (about 80 ms per notification in the Action Center) is read only when that finds nothing. A thread of its own removes dismissed toasts (`RemoveNotification`). See [notification delivery](../explanation/notification-delivery.md) |
| `caps_lock` | "Caps Lock on/off"; an arrow (rank 1) in the pill group and the header while it is on | a low-level keyboard hook on a thread of its own that only wakes the activity when the Caps Lock key goes down; the lock state is then read from Windows, and no other key is looked at |
| `updated` | "Updated to <version>" (the running build's version) for 3 s, once, right after the in-app updater installed a new version; a notice, so a snooze drops it | the `--updated` command-line argument the updater passes when it starts the notch again, read once by the host at start-up (`platform/launch_arguments.rs`); a start without it shows nothing and runs no timer |
| `downloads` | a 340 DIP card when a browser download starts, for 4 s: the file's name when the browser gives one (Firefox does), else "Preparing download…" (Chromium's partial file has no name until the end); a download icon (`Icon::Download`, rank 7) in the pill group and the header while any download runs; a card when one finishes, for 5 s, with the file's own icon, its name and size ("Downloaded · 17.8 MB", 1024 steps like Explorer). The pointer on the finish card holds it and adds Open (the file) and Show in folder (Explorer with the file selected); it goes 1.5 s after the pointer leaves. A cancelled download shows no finish card, and its icon goes. Optional: `activity.downloads`, on by default | file names in the Downloads folder only (`platform/downloads_folder.rs`): `ReadDirectoryChangesW` for changes of file names, on a thread of its own, no subfolders (`downloads/watcher.rs`). A partial file ends in `.crdownload`, `.part`, `.partial` or `.opdownload`, and `downloads/tracker.rs` turns renames and removals into started, finished and gone. Only a partial file that appears while the notch runs is a download, so abandoned ones already in the folder show nothing. Firefox's `name.ABCD1234.ext.part` shows as `name.ext`: only a segment of 8 upper case letters and digits before the extension is dropped. When the watcher's buffer overflows, the folder is listed again, so no icon stays for a download that ended. A one-minute timer runs only while a download is tracked and drops one whose file has not grown for 20 checks. Limits: no percentage (the activity never reads progress), the Downloads folder only (a browser saving elsewhere shows nothing), file names only: contents are never read and nothing is sent anywhere |

## Opening a notification's app

`UserNotificationListener` gives no launch arguments, so Open (`platform/toast_activation.rs`) reads the toast's XML
from Windows' notification database (`%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`, opened
read-only through Windows' own `winsqlite3.dll`; the listener's id is the database's `Notification.Id`) and tries, in
order, until one works:

| `activationType` of the toast | Tried |
| --- | --- |
| foreground, with `launch` text | the app's toast activator (`INotificationActivationCallback::Activate` with the toast's `launch` text, which is what Windows itself does on a click), the `launch` text as a URI when it is one, the `launch` text as launch arguments of a packaged app, then starting the app |
| foreground, without `launch` text | starting the app (an activator given no text can name no target) |
| protocol | the `launch` URI, then starting the app |
| background | starting the app |

The activator's class comes from the package manifest (`ToastActivatorCLSID`), else
`HKCU\Software\Classes\AppUserModelId\<id>\CustomActivator`, else the app's Start menu shortcut. The activator call
runs on a thread of its own, since an app can leave it unanswered; while one for an app is still unanswered, another
click on that app skips its activator, and at most three such threads run at once (`toast_activation/click_limits.rs`).
Starting the app asks
`IApplicationActivationManager::ActivateApplication` for a packaged app, which brings it to the front, else opens
`shell:AppsFolder\<id>`, which brings a running single-instance app forward.

An activator can answer with success and show nothing, so a way counts only when a window other than the notch and
the one in front at the click comes to the front within 3 s; otherwise the next way is tried. The wait is a hook on
foreground changes, on a thread that ends, unhooked, as soon as a window comes forward or the wait is over. All the
waits of one click share 5 s: the activator call and the window waits end at that deadline, and a way that comes after
it is skipped. Starting the app is the last way, is tried even after the deadline, and counts as soon as Windows
accepts it. Each way and its result go to the `FOLDLINE_DEBUG` log.

- WhatsApp (the Store app) declares an activator, so Open hands it the toast's own `launch` text; the conversation
  opens when that text names one, as with Windows' banner. A WhatsApp toast that names no chat
  (`action=LaunchApp`) opens WhatsApp.
- A toast without `launch` (Discord, Warp) starts or brings forward the app, not the message: nothing in the stored
  toast names the channel.
- A toast the database no longer holds (the app or the user cleared it) only starts the app.
- Open also removes the toast from the Action Center; the app may already have removed it.
