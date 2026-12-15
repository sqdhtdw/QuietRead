use crate::models::SystemFont;
#[cfg(windows)]
use std::collections::BTreeSet;

#[cfg(windows)]
const RECOMMENDED_PREFIXES: &[&str] = &[
    "LXGW WenKai",
    "霞鹜文楷",
    "Source Han Serif",
    "思源宋体",
    "Noto Serif SC",
    "Noto Serif CJK",
    "Source Han Sans",
    "思源黑体",
    "Noto Sans SC",
    "Noto Sans CJK",
    "FangSong",
    "仿宋",
    "STFangsong",
    "KaiTi",
    "楷体",
    "STKaiti",
    "SimSun",
    "宋体",
    "NSimSun",
    "STSong",
    "Microsoft YaHei",
    "微软雅黑",
    "HarmonyOS Sans",
    "PingFang SC",
];

#[cfg(windows)]
fn is_recommended(family: &str) -> bool {
    RECOMMENDED_PREFIXES
        .iter()
        .any(|prefix| family.eq_ignore_ascii_case(prefix) || family.starts_with(prefix))
}

#[cfg(windows)]
pub fn enumerate_system_fonts() -> Vec<SystemFont> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Graphics::Gdi::{
        EnumFontFamiliesExW, GetDC, ReleaseDC, DEFAULT_CHARSET, ENUMLOGFONTEXW, LOGFONTW,
        TEXTMETRICW,
    };

    unsafe extern "system" fn callback(
        lpelfe: *const LOGFONTW,
        _lpntme: *const TEXTMETRICW,
        _font_type: u32,
        lparam: isize,
    ) -> i32 {
        if lpelfe.is_null() || lparam == 0 {
            return 1;
        }
        let enum_font = &*(lpelfe as *const ENUMLOGFONTEXW);
        let raw = &enum_font.elfLogFont.lfFaceName;
        let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
        let name = String::from_utf16_lossy(&raw[..len]);
        let trimmed = name.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('@') {
            let set = &mut *(lparam as *mut BTreeSet<String>);
            set.insert(trimmed.to_string());
        }
        1
    }

    let mut set: BTreeSet<String> = BTreeSet::new();
    unsafe {
        let hdc = GetDC(null_mut());
        if !hdc.is_null() {
            let mut lf: LOGFONTW = std::mem::zeroed();
            lf.lfCharSet = DEFAULT_CHARSET;
            EnumFontFamiliesExW(
                hdc,
                &lf,
                Some(callback),
                (&mut set as *mut BTreeSet<String>) as isize,
                0,
            );
            ReleaseDC(null_mut(), hdc);
        }
    }

    let mut recommended = Vec::new();
    let mut others = Vec::new();
    for family in set {
        if is_recommended(&family) {
            recommended.push(SystemFont {
                family,
                recommended: true,
            });
        } else {
            others.push(SystemFont {
                family,
                recommended: false,
            });
        }
    }
    recommended.extend(others);
    recommended
}

#[cfg(not(windows))]
pub fn enumerate_system_fonts() -> Vec<SystemFont> {
    Vec::new()
}
