//! Is anyone using this computer? Indexing is gentle by default: one model at a time on a few
//! cores, pausing when other programs are busy. When nobody has touched the keyboard, mouse or
//! trackpad for a few minutes and the computer runs on mains power, it may use more cores, and
//! goes back to gentle the moment someone does.
use std::time::{Duration, Instant};

/// Minutes without input before indexing speeds up.
pub const AWAY: Duration = Duration::from_secs(180);

/// Seconds since the last keyboard, mouse or trackpad input, where the system can tell.
pub fn seconds_since_input() -> Option<f64> {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGEventSourceSecondsSinceLastEventType(source: i32, event: u32) -> f64;
        }
        // Combined session state, any input event.
        let s = unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) };
        return s.is_finite().then_some(s);
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{System::SystemInformation::GetTickCount, UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO}};
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return None;
        }
        let now = unsafe { GetTickCount() };
        return Some(now.wrapping_sub(info.dwTime) as f64 / 1000.);
    }
    #[allow(unreachable_code)]
    None
}

/// Whether the computer runs on mains power (true for desktops, and when it can't be told).
pub fn on_mains() -> bool {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("/usr/bin/pmset").args(["-g", "batt"]).output();
        return match out {
            Ok(o) => !String::from_utf8_lossy(&o.stdout).contains("'Battery Power'"),
            Err(_) => true,
        };
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
            return true;
        }
        return s.ACLineStatus != 0;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // A battery that is discharging means no mains power.
        let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else { return true };
        for e in dir.flatten() {
            let read = |f: &str| std::fs::read_to_string(e.path().join(f)).unwrap_or_default();
            if read("type").trim() == "Battery" && read("status").trim() == "Discharging" {
                return false;
            }
        }
        return true;
    }
    #[allow(unreachable_code)]
    true
}

/// Whether the system reports thermal pressure (macOS: "moderate" or higher, when it starts
/// slowing the chip down). Other systems don't report it, so there only the rests apply.
pub fn hot() -> bool {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn notify_register_check(name: *const libc::c_char, token: *mut libc::c_int) -> u32;
            fn notify_get_state(token: libc::c_int, state: *mut u64) -> u32;
        }
        static TOKEN: std::sync::OnceLock<Option<libc::c_int>> = std::sync::OnceLock::new();
        let token = TOKEN.get_or_init(|| {
            let mut t = 0;
            (unsafe { notify_register_check(c"com.apple.system.thermalpressurelevel".as_ptr(), &mut t) } == 0).then_some(t)
        });
        let mut level = 0u64;
        return token.is_some_and(|t| unsafe { notify_get_state(t, &mut level) } == 0 && level > 0);
    }
    #[allow(unreachable_code)]
    false
}

/// How long to rest after a piece of background work: as long as it took, three times that on
/// battery, and not at all while nobody is at the computer and it's on mains power.
pub fn rest_for(work: Duration, fast: bool, mains: bool) -> Duration {
    if fast {
        return Duration::ZERO;
    }
    (work * if mains { 1 } else { 3 }).min(Duration::from_secs(30))
}

/// Decides, at most every few seconds, whether indexing may go faster.
pub struct Away {
    checked: Instant,
    power_checked: Instant,
    pub mains: bool,
    /// Where input can't be read (Linux): since when other programs have been nearly idle.
    quiet_since: Option<Instant>,
    pub away: bool,
}
impl Default for Away {
    fn default() -> Self {
        Self::new()
    }
}
impl Away {
    pub fn new() -> Self {
        let long_ago = Instant::now() - Duration::from_secs(3600);
        Self { checked: long_ago, power_checked: long_ago, mains: true, quiet_since: None, away: false }
    }
    /// `others_cpu`: what other programs use, in percent of the whole machine.
    pub fn update(&mut self, others_cpu: f32) -> bool {
        if self.checked.elapsed() < Duration::from_secs(3) {
            return self.away;
        }
        self.checked = Instant::now();
        if self.power_checked.elapsed() > Duration::from_secs(60) {
            self.power_checked = Instant::now();
            self.mains = on_mains();
        }
        let idle = match seconds_since_input() {
            Some(s) => s >= AWAY.as_secs_f64(),
            None => {
                if others_cpu < 8. {
                    self.quiet_since.get_or_insert_with(Instant::now).elapsed() >= AWAY
                } else {
                    self.quiet_since = None;
                    false
                }
            }
        };
        self.away = idle && self.mains;
        self.away
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_work_rests_unless_away_on_mains() {
        let s = Duration::from_secs;
        assert_eq!(rest_for(s(2), false, true), s(2));
        assert_eq!(rest_for(s(2), false, false), s(6));
        assert_eq!(rest_for(s(2), true, true), Duration::ZERO);
        assert_eq!(rest_for(s(600), false, true), s(30));
        hot(); // must not crash where the system has no such report
    }
}
