//! Writes the laptop panel's brightness into the active power plan, which Windows applies to the panel.

use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree, WIN32_ERROR},
        System::Power::{
            GetSystemPowerStatus, PowerGetActiveScheme, PowerSetActiveScheme, PowerWriteACValueIndex,
            PowerWriteDCValueIndex, SYSTEM_POWER_STATUS,
        },
    },
    core::{GUID, Result},
};

/// GUID_VIDEO_SUBGROUP, the "Display" subgroup of a power plan.
const VIDEO_SUBGROUP: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
/// The plan's "Display brightness" (`VIDEONORMALLEVEL`); it is also the GUID the notch listens to for changes.
pub const BRIGHTNESS_SETTING: GUID = GUID::from_u128(0xaded5e82_b909_4619_9949_f5d71dac0bcb);

const AC_LINE_ON: u8 = 1;
const AC_LINE_OFF: u8 = 0;

/// Which of the plan's two values to write: only the power source in use, or both while it is unknown.
fn sources_to_write(ac_line_status: u8) -> (bool, bool) {
    match ac_line_status {
        AC_LINE_ON => (true, false),
        AC_LINE_OFF => (false, true),
        _ => (true, true),
    }
}

/// Sets the panel brightness to `percent` (0..=100) for the power source in use.
pub fn write_percent(percent: u32) -> Result<()> {
    let percent = percent.min(100);
    let mut status = SYSTEM_POWER_STATUS::default();
    // An unknown power source writes both values, so a failed read is not an error.
    let ac_line_status = unsafe { GetSystemPowerStatus(&mut status) }.map_or(u8::MAX, |()| status.ACLineStatus);
    let (write_ac, write_dc) = sources_to_write(ac_line_status);

    let mut scheme: *mut GUID = std::ptr::null_mut();
    // SAFETY: on success Windows stores a LocalAlloc'd GUID in `scheme`, freed below.
    unsafe { PowerGetActiveScheme(None, &mut scheme) }.ok()?;
    let result = (|| {
        // SAFETY: `scheme` is the valid GUID the call above returned.
        let scheme_guid = unsafe { *scheme };
        if write_ac {
            unsafe {
                PowerWriteACValueIndex(None, &scheme_guid, Some(&VIDEO_SUBGROUP), Some(&BRIGHTNESS_SETTING), percent)
            }
            .ok()?;
        }
        if write_dc {
            // The binding returns the raw error code here, unlike the AC variant.
            WIN32_ERROR(unsafe {
                PowerWriteDCValueIndex(None, &scheme_guid, Some(&VIDEO_SUBGROUP), Some(&BRIGHTNESS_SETTING), percent)
            })
            .ok()?;
        }
        // Applying the plan again is what makes Windows change the panel.
        unsafe { PowerSetActiveScheme(None, Some(&scheme_guid)) }.ok()
    })();
    // SAFETY: `scheme` came from PowerGetActiveScheme and is not used after this.
    unsafe { LocalFree(Some(HLOCAL(scheme.cast()))) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_power_source_in_use_is_written() {
        assert_eq!(sources_to_write(AC_LINE_ON), (true, false));
        assert_eq!(sources_to_write(AC_LINE_OFF), (false, true));
    }

    #[test]
    fn an_unknown_power_source_writes_both_values() {
        assert_eq!(sources_to_write(255), (true, true));
    }
}
