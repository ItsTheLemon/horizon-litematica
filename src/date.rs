//! `SimpleDateFormat` in local time.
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
    gmtoff: i64,
    zone: *const u8,
}

#[cfg(not(windows))]
unsafe extern "C" {
    fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
}
// Windows has the same call with the arguments the other way round; it fills the nine numbers at the start of `Tm`.
#[cfg(windows)]
unsafe extern "C" {
    fn _localtime64_s(out: *mut Tm, time: *const i64) -> i32;
}
#[cfg(windows)]
unsafe fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm {
    // SAFETY: the caller passes valid pointers.
    if unsafe { _localtime64_s(out, time) } == 0 { out } else { std::ptr::null_mut() }
}

/// `dateFormatString` with the `SimpleDateFormat` fields it commonly holds.
pub fn date(pattern: &str) -> String {
    date_of(crate::schematic::now_ms(), pattern)
}
fn local(ms: i64) -> Tm {
    let secs = ms.div_euclid(1000);
    let mut tm = Tm { sec: 0, min: 0, hour: 0, day: 1, month: 0, year: 70, wday: 0, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: `Tm` is the C `struct tm` of macOS and Linux, and both pointers are valid.
    unsafe { localtime_r(&secs, &mut tm) };
    tm
}
/// `RFC_1123_DATE_TIME`, now.
pub fn rfc1123() -> String {
    let t = local(crate::schematic::now_ms());
    let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][t.wday as usize % 7];
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][t.month as usize % 12];
    let off = t.gmtoff / 60;
    let zone = if off == 0 { "GMT".into() } else { format!("{}{:02}{:02}", if off < 0 { '-' } else { '+' }, off.abs() / 60, off.abs() % 60) };
    format!("{day}, {} {month} {} {:02}:{:02}:{:02} {zone}", t.day, t.year + 1900, t.hour, t.min, t.sec)
}
pub fn date_of(ms: i64, pattern: &str) -> String {
    let tm = local(ms);
    pattern
        .replace("yyyy", &format!("{:04}", tm.year + 1900))
        .replace("MM", &format!("{:02}", tm.month + 1))
        .replace("dd", &format!("{:02}", tm.day))
        .replace("HH", &format!("{:02}", tm.hour))
        .replace("mm", &format!("{:02}", tm.min))
        .replace("ss", &format!("{:02}", tm.sec))
        .replace("SSS", &format!("{:03}", ms.rem_euclid(1000)))
}
