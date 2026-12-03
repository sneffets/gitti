//! Whether a terminal shows a light or a dark background, for gitty's Auto theme
//! ([`ThemeChoice::System`](crate::theme_choice::ThemeChoice::System)).
//!
//! On unix the terminal is asked (OSC 11 "what is your background colour?"), followed by a
//! primary device attributes query (DA1) that every terminal answers: its answer ends the
//! wait, so a terminal that ignores OSC 11 costs one round trip, not a timeout. Without an
//! answer (Windows, a terminal that answers nothing within [`TIMEOUT_MS`]) `COLORFGBG`
//! (rxvt, Konsole, …) decides; with neither the result is `None` and gitty stays dark.

use crate::theme_choice::Appearance;

/// How long to wait for the terminal's answers.
pub const TIMEOUT_MS: u64 = 200;

/// The background's appearance, asked once at start (see the module docs). Call it
/// before anything else reads the terminal's input (crossterm's event reader).
pub fn detect() -> Option<Appearance> {
    #[cfg(unix)]
    if let Some(rgb) = unix::query_background(TIMEOUT_MS) {
        return Some(appearance_of(rgb));
    }
    std::env::var("COLORFGBG").ok().and_then(|v| from_colorfgbg(&v))
}

/// Light or dark by the colour's relative luminance.
pub fn appearance_of([r, g, b]: [u8; 3]) -> Appearance {
    let lum = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
    if lum >= 128. {
        Appearance::Light
    } else {
        Appearance::Dark
    }
}

/// `COLORFGBG="fg;bg"` (also `fg;default;bg`): the background is the last field, a colour
/// index of the 16 system colours (7 and 9–15 are light).
pub fn from_colorfgbg(v: &str) -> Option<Appearance> {
    let bg: u8 = v.rsplit(';').next()?.trim().parse().ok()?;
    Some(match bg {
        7 | 9..=15 => Appearance::Light,
        0..=6 | 8 => Appearance::Dark,
        _ => return None,
    })
}

/// The colour in a terminal's OSC 11 answer (`ESC ] 11 ; rgb:RRRR/GGGG/BBBB` ended by BEL
/// or ST; 1–4 hex digits per component, `rgba:` with a fourth one), anywhere in `bytes`.
pub fn parse_osc11(bytes: &[u8]) -> Option<[u8; 3]> {
    let text = String::from_utf8_lossy(bytes);
    let at = text.find("\x1b]11;")? + 5;
    let rest = &text[at..];
    let end = rest.find(['\x07', '\x1b']).unwrap_or(rest.len());
    let spec = &rest[..end];
    let comps = spec
        .strip_prefix("rgb:")
        .or_else(|| spec.strip_prefix("rgba:"))?;
    let mut out = [0u8; 3];
    let mut parts = comps.split('/');
    for slot in &mut out {
        let p = parts.next()?;
        if p.is_empty() || p.len() > 4 {
            return None;
        }
        let v = u32::from_str_radix(p, 16).ok()?;
        // Scale 1–4 hex digits to 0–255.
        let max = (1u32 << (4 * p.len() as u32)) - 1;
        *slot = ((v * 255 + max / 2) / max) as u8;
    }
    Some(out)
}

/// Whether `bytes` hold a complete DA1 answer (`ESC [ ? … c`).
fn has_da1(bytes: &[u8]) -> bool {
    bytes
        .windows(3)
        .position(|w| w == b"\x1b[?")
        .is_some_and(|i| bytes[i + 3..].contains(&b'c'))
}

#[cfg(unix)]
mod unix {
    use std::io::Write as _;
    use std::os::fd::AsRawFd as _;
    use std::time::{Duration, Instant};

    /// Asks the controlling terminal (`/dev/tty`); `None` without a terminal, without an
    /// OSC 11 answer or after `timeout_ms`.
    pub fn query_background(timeout_ms: u64) -> Option<[u8; 3]> {
        let mut tty = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .ok()?;
        let fd = tty.as_raw_fd();
        // SAFETY: plain termios calls on an open fd; the original settings are restored.
        let mut orig: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut orig) } != 0 {
            return None;
        }
        let mut raw = orig;
        raw.c_lflag &= !(libc::ICANON | libc::ECHO);
        raw.c_cc[libc::VMIN] = 0;
        raw.c_cc[libc::VTIME] = 0;
        if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &raw) } != 0 {
            return None;
        }
        let answer = ask(&mut tty, fd, timeout_ms);
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &orig) };
        super::parse_osc11(&answer?)
    }

    fn ask(tty: &mut std::fs::File, fd: i32, timeout_ms: u64) -> Option<Vec<u8>> {
        tty.write_all(b"\x1b]11;?\x1b\\\x1b[c").ok()?;
        tty.flush().ok()?;
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut buf = Vec::new();
        while !super::has_da1(&buf) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid pollfd.
            let n = unsafe { libc::poll(&mut pfd, 1, left.as_millis() as libc::c_int) };
            if n <= 0 {
                break;
            }
            let mut chunk = [0u8; 256];
            // SAFETY: reads into a local buffer of its length.
            let r = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
            if r <= 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..r as usize]);
        }
        Some(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gitti_test::test]
    fn parses_osc11_answers() {
        assert_eq!(parse_osc11(b"\x1b]11;rgb:ffff/ffff/ffff\x1b\\"), Some([255, 255, 255]));
        assert_eq!(parse_osc11(b"\x1b]11;rgb:1e1e/2525/2c2c\x07\x1b[?62;c"), Some([30, 37, 44]));
        assert_eq!(parse_osc11(b"\x1b]11;rgb:f/8/0\x07"), Some([255, 136, 0]));
        assert_eq!(parse_osc11(b"\x1b]11;rgba:0000/0000/0000/ffff\x07"), Some([0, 0, 0]));
        assert_eq!(parse_osc11(b"\x1b[?62;22c"), None);
        assert_eq!(parse_osc11(b"\x1b]11;#ffffff\x07"), None);
    }

    #[gitti_test::test]
    fn da1_ends_the_wait() {
        assert!(!has_da1(b"\x1b]11;rgb:0/0/0\x07"));
        assert!(!has_da1(b"\x1b[?62;22"));
        assert!(has_da1(b"\x1b]11;rgb:0/0/0\x07\x1b[?62;22c"));
    }

    #[gitti_test::test]
    fn light_or_dark() {
        assert_eq!(appearance_of([255, 255, 255]), Appearance::Light);
        assert_eq!(appearance_of([0xfd, 0xf6, 0xe3]), Appearance::Light);
        assert_eq!(appearance_of([30, 37, 44]), Appearance::Dark);
        assert_eq!(from_colorfgbg("15;0"), Some(Appearance::Dark));
        assert_eq!(from_colorfgbg("0;default;15"), Some(Appearance::Light));
        assert_eq!(from_colorfgbg("0;7"), Some(Appearance::Light));
        assert_eq!(from_colorfgbg("default"), None);
    }
}
