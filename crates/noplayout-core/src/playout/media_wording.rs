//! D-064 engine copy, verbatim from the approved D64 wording sheet.
use super::wording::fill;
use crate::media::ErrorCategory;
use crate::playout::{MediaDelivery, OnAirHold};

pub const NOT_SAVED: &str = "{field} isn't saved for offline: if the renderer restarts, it loads the image from the web again.";
pub const REFUSED: &str = "{field} won't show on air: {reason}";
pub const REJECTED: &str = REFUSED;
pub const LARGE_IMAGE: &str =
    "Large image ({w} × {h}). Images up to 2048 × 2048 use less memory on air.";
pub const CHANGED_SINCE_SAVED: &str = "This image changed on the website since the show was saved.";
pub const APPROVE_ON_PLAYOUT_COMPUTER: &str = "Images from devices on your local network can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.";
pub const APPROVE_HOST_ON_PLAYOUT_COMPUTER: &str = "Images from {host} can only be allowed on the playout computer. Open noPlayout there and press Allow… on the image.";
pub const APPROVAL_ADDED: &str = "Images from {host} allowed on this computer";
pub const APPROVAL_REMOVED: &str = "Images from {host} removed from the allowed list";
// D64-68…72 (+71b)
pub const ADDRESS_NOT_IN_SHOW: &str = "No item in this show uses this web address now. Check the field: its address may have just changed.";
pub const NO_PREVIOUS_IMAGE: &str =
    "There's no other saved image of this web address to switch to. The current one stays in use.";
pub const PREVIOUS_COPY_MISSING: &str = "The other saved image of this web address is no longer on this computer, so noPlayout can't switch to it. The current one stays in use.";
pub const LAN_HOST_INVALID: &str = "noPlayout can't read this device. Write it as name:port or IP address:port, such as stats-pc.local:8080.";
pub const LAN_HOST_DUPLICATE: &str = "This device is already in the list.";
pub const LAN_HOSTS_TOO_MANY: &str = "noPlayout already allows images from 64 devices on your network, the most it keeps. Remove one in ⚙ Settings → General → Images from your network, then try again.";

pub fn display_host(host: &str) -> String {
    host.strip_suffix(":80")
        .or_else(|| host.strip_suffix(":443"))
        .unwrap_or(host)
        .to_owned()
}

pub fn reason(category: ErrorCategory, host: Option<&str>) -> String {
    match category {
        ErrorCategory::Unreachable => "The website can't be reached.".into(),
        ErrorCategory::Timeout => "The website didn't answer in time.".into(),
        ErrorCategory::BlockedAddress => "noPlayout doesn't load images from this address.".into(),
        ErrorCategory::LanNotApproved => fill(
            "Images from {host} need your OK on this computer.",
            &[("host", &host.map(display_host).unwrap_or_default())],
        ),
        ErrorCategory::NotAnImage => "This address gives a web page, not an image.".into(),
        ErrorCategory::TooLarge => "This image is too large.".into(),
        ErrorCategory::UnsafeSvg => {
            "This SVG contains scripts or links to other files, so noPlayout won't use it.".into()
        }
        ErrorCategory::Tls => {
            "The website's security certificate isn't valid, so noPlayout won't use it.".into()
        }
        ErrorCategory::HttpStatus => "The website won't send this image.".into(),
    }
}

pub fn on_air(hold: &OnAirHold) -> String {
    if hold.held == MediaDelivery::None {
        match hold.next {
            MediaDelivery::Copy => {
                return "On air it shows no image. The next TAKE shows the saved copy.".into();
            }
            MediaDelivery::Web => {
                return "On air it shows no image. The next TAKE loads the image from the web."
                    .into();
            }
            MediaDelivery::None => {} // Equal deliveries are never reported as a hold.
        }
    }
    if hold.next == MediaDelivery::None {
        return "On air it keeps the image it went on with. The next TAKE shows no image.".into();
    }
    if hold.held == MediaDelivery::Web && hold.next == MediaDelivery::Copy {
        return "On air it loaded the image from the web. The next TAKE uses the saved copy."
            .into();
    }
    if hold.held == MediaDelivery::Copy
        && hold.next == MediaDelivery::Copy
        && let Some(time) = hold.held_fetched_at.and_then(local_time)
    {
        return fill(
            "On air it keeps the image from {time}. The next TAKE shows the new one.",
            &[("time", &time)],
        );
    }
    "On air it keeps the image it went on with. The next TAKE shows the new one.".into()
}

/// Local wall-clock display only; failure uses the approved unknown-time form (D64-53).
fn local_time(ms: i64) -> Option<String> {
    let (year, month, day, hour, minute, second) = calendar(ms)?;
    let today = calendar(crate::outputs::utc_ms() as i64)?;
    if (year, month, day) == (today.0, today.1, today.2) {
        Some(format!("{hour:02}:{minute:02}:{second:02}"))
    } else {
        let month = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ]
        .get(usize::try_from(month).ok()?)?;
        Some(format!("{day} {month} {hour:02}:{minute:02}"))
    }
}

#[cfg(unix)]
fn calendar(ms: i64) -> Option<(i32, i32, i32, i32, i32, i32)> {
    let seconds: libc::time_t = ms / 1000;
    let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: both pointers refer to valid storage; localtime_r initializes tm on success.
    if unsafe { libc::localtime_r(&seconds, tm.as_mut_ptr()) }.is_null() {
        return None;
    }
    // SAFETY: the non-null return above means localtime_r initialized the output.
    let tm = unsafe { tm.assume_init() };
    Some((
        tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec,
    ))
}

#[cfg(windows)]
fn calendar(ms: i64) -> Option<(i32, i32, i32, i32, i32, i32)> {
    #[repr(C)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        day: i32,
        month: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
    }
    #[link(name = "ucrt")]
    unsafe extern "C" {
        fn _localtime64_s(out: *mut Tm, seconds: *const i64) -> i32;
    }
    let seconds = ms / 1000;
    let mut tm = std::mem::MaybeUninit::<Tm>::uninit();
    // SAFETY: the UCRT's struct tm is nine C ints; pointers reference valid storage.
    if unsafe { _localtime64_s(tm.as_mut_ptr(), &seconds) } != 0 {
        return None;
    }
    // SAFETY: the successful call initialized the complete struct.
    let tm = unsafe { tm.assume_init() };
    Some((tm.year, tm.month, tm.day, tm.hour, tm.min, tm.sec))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_on_air_selection_covers_every_constructible_delivery_pair() {
        use MediaDelivery::{Copy, None as Blank, Web};
        let cases = [
            (
                Blank,
                Copy,
                "D64-79",
                "On air it shows no image. The next TAKE shows the saved copy.",
            ),
            (
                Blank,
                Web,
                "D64-80",
                "On air it shows no image. The next TAKE loads the image from the web.",
            ),
            (
                Copy,
                Blank,
                "D64-52",
                "On air it keeps the image it went on with. The next TAKE shows no image.",
            ),
            (
                Web,
                Blank,
                "D64-52",
                "On air it keeps the image it went on with. The next TAKE shows no image.",
            ),
            (
                Web,
                Copy,
                "D64-51",
                "On air it loaded the image from the web. The next TAKE uses the saved copy.",
            ),
            (
                Copy,
                Copy,
                "D64-53",
                "On air it keeps the image it went on with. The next TAKE shows the new one.",
            ),
            (
                Copy,
                Web,
                "D64-53",
                "On air it keeps the image it went on with. The next TAKE shows the new one.",
            ),
            (
                Web,
                Web,
                "D64-53",
                "On air it keeps the image it went on with. The next TAKE shows the new one.",
            ),
        ];
        for (held, next, id, expected) in cases {
            assert_eq!(
                on_air(&OnAirHold {
                    held,
                    held_fetched_at: None,
                    next
                }),
                expected,
                "{id}: {held:?} → {next:?}"
            );
        }
        let time = 1_797_070_200_000;
        assert_eq!(
            on_air(&OnAirHold {
                held: Copy,
                held_fetched_at: Some(time),
                next: Copy
            }),
            format!(
                "On air it keeps the image from {}. The next TAKE shows the new one.",
                local_time(time).unwrap()
            )
        );
    }
}
