//! Names, publishers and pictures of program files; each file is asked once.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use gpui_kit::{ImageFrame, RenderImage};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, QueryDosDeviceW, VerQueryValueW};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON, PrivateExtractIconsW};
use windows_core::{HSTRING, PCWSTR};

use super::text;

#[derive(Clone, Default, Debug)]
pub struct FileInfo {
    pub description: String,
    pub company: String,
}

static FILES: LazyLock<Mutex<HashMap<String, FileInfo>>> = LazyLock::new(Mutex::default);
static ICONS: LazyLock<Mutex<HashMap<String, Option<Arc<RenderImage>>>>> = LazyLock::new(Mutex::default);

pub fn file(path: &str) -> FileInfo {
    if path.is_empty() {
        return FileInfo::default();
    }
    if let Some(f) = FILES.lock().unwrap().get(path) {
        return f.clone();
    }
    let f = version(path).unwrap_or_default();
    FILES.lock().unwrap().insert(path.into(), f.clone());
    f
}

fn version(path: &str) -> Option<FileInfo> {
    let file = HSTRING::from(path);
    unsafe {
        let n = GetFileVersionInfoSizeW(&file, None);
        if n == 0 {
            return None;
        }
        let mut room = vec![0u8; n as usize];
        GetFileVersionInfoW(&file, None, n, room.as_mut_ptr().cast()).ok()?;
        let ask = |what: &str| {
            let (mut at, mut len) = (std::ptr::null_mut(), 0);
            VerQueryValueW(room.as_ptr().cast(), &HSTRING::from(what), &mut at, &mut len).as_bool().then_some((at, len as usize)).filter(|x| x.1 > 0 && !x.0.is_null())
        };
        let (at, len) = ask(r"\VarFileInfo\Translation")?;
        let langs = std::slice::from_raw_parts(at.cast::<[u16; 2]>(), len / 4);
        let mut keys: Vec<String> = langs.iter().map(|l| format!("{:04x}{:04x}", l[0], l[1])).collect();
        keys.push("040904b0".into());
        let read = |name: &str| {
            keys.iter()
                .find_map(|k| {
                    let (at, len) = ask(&format!(r"\StringFileInfo\{k}\{name}"))?;
                    let t = text(std::slice::from_raw_parts(at.cast::<u16>(), len)).trim().to_string();
                    (!t.is_empty()).then_some(t)
                })
                .unwrap_or_default()
        };
        Some(FileInfo { description: read("FileDescription"), company: read("CompanyName") })
    }
}

/// The picture of a file, if it was read already.
pub fn icon(path: &str) -> Option<Arc<RenderImage>> {
    ICONS.lock().unwrap().get(path).cloned().flatten()
}

/// Reads the picture of a file; true when it was not known before.
pub fn load_icon(path: &str) -> bool {
    if path.is_empty() || ICONS.lock().unwrap().contains_key(path) {
        return false;
    }
    let made = draw(path);
    ICONS.lock().unwrap().insert(path.into(), made);
    true
}

const SIDE: i32 = 32;

fn draw(path: &str) -> Option<Arc<RenderImage>> {
    let mut name = [0u16; 260];
    let w: Vec<u16> = path.encode_utf16().collect();
    if w.len() >= name.len() {
        return None;
    }
    name[..w.len()].copy_from_slice(&w);
    unsafe {
        let mut icon = [HICON::default()];
        if PrivateExtractIconsW(&name, 0, SIDE, SIDE, Some(&mut icon), None, 0) == 0 || icon[0].is_invalid() {
            // (links and programs without a picture have the one the Explorer shows)
            let mut f = SHFILEINFOW::default();
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            SHGetFileInfoW(&HSTRING::from(path), Default::default(), Some(&mut f), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
            icon[0] = f.hIcon;
            if icon[0].is_invalid() {
                return None;
            }
        }
        let dc = CreateCompatibleDC(None);
        let head = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: SIDE, biHeight: -SIDE, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &head, DIB_RGB_COLORS, &mut bits, None, 0);
        let mut out = None;
        if let Ok(bmp) = bmp {
            let old = SelectObject(dc, bmp.into());
            let n = (SIDE * SIDE * 4) as usize;
            std::ptr::write_bytes(bits.cast::<u8>(), 0, n);
            let _ = DrawIconEx(dc, 0, 0, icon[0], SIDE, SIDE, 0, None, DI_NORMAL);
            let mut px = std::slice::from_raw_parts(bits.cast::<u8>(), n).to_vec();
            // (an old icon without transparency of its own)
            if px.chunks_exact(4).all(|c| c[3] == 0) {
                px.chunks_exact_mut(4).filter(|c| c[..3] != [0, 0, 0]).for_each(|c| c[3] = 255);
            }
            // (GDI leaves the colours multiplied by the transparency)
            px.chunks_exact_mut(4).filter(|c| c[3] > 0 && c[3] < 255).for_each(|c| {
                let a = c[3] as u32;
                c[..3].iter_mut().for_each(|v| *v = (*v as u32 * 255 / a).min(255) as u8);
            });
            out = ImageFrame::from_bgra(SIDE as u32, SIDE as u32, px, std::time::Duration::ZERO).ok().map(|f| Arc::new(RenderImage::from_frames([f])));
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(dc);
        let _ = DestroyIcon(icon[0]);
        out
    }
}

/// `\Device\HarddiskVolume3\Windows\x.exe` as `C:\Windows\x.exe`.
pub fn dos_path(nt: &str) -> String {
    static DRIVES: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
        ('A'..='Z')
            .filter_map(|l| {
                let mut to = [0u16; 512];
                let n = unsafe { QueryDosDeviceW(&HSTRING::from(format!("{l}:")), Some(&mut to)) };
                (n > 0).then(|| (text(&to), format!("{l}:")))
            })
            .collect()
    });
    replace_device(nt, &DRIVES)
}

fn replace_device(nt: &str, drives: &[(String, String)]) -> String {
    for (dev, letter) in drives {
        // (the network figures have it all in small letters)
        let same = nt.get(..dev.len()).is_some_and(|n| n.eq_ignore_ascii_case(dev));
        if let Some(rest) = nt.get(dev.len()..).filter(|r| same && r.starts_with('\\')) {
            return format!("{letter}{rest}");
        }
    }
    nt.to_string()
}

/// The program of a command line, with `%NAMES%` filled in.
pub fn program_of(command: &str) -> String {
    let mut full = [0u16; 2048];
    let c = super::wide(command);
    let n = unsafe { windows::Win32::System::Environment::ExpandEnvironmentStringsW(PCWSTR(c.as_ptr()), Some(&mut full)) };
    let c = if n > 0 { text(&full) } else { command.to_string() };
    split_program(c.trim())
}

fn split_program(c: &str) -> String {
    if let Some(r) = c.strip_prefix('"') {
        return r.split('"').next().unwrap_or_default().to_string();
    }
    // (unquoted paths may have spaces: up to the ending of a program)
    match c.to_ascii_lowercase().find(".exe") {
        Some(i) => c[..i + 4].to_string(),
        None => c.split(' ').next().unwrap_or_default().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_become_letters() {
        let d = [(r"\Device\HarddiskVolume3".to_string(), "C:".to_string()), (r"\Device\HarddiskVolume31".to_string(), "E:".to_string())];
        assert_eq!(replace_device(r"\Device\HarddiskVolume31\a.exe", &d), r"E:\a.exe");
        assert_eq!(replace_device(r"\Device\HarddiskVolume3\a.exe", &d), r"C:\a.exe");
        assert_eq!(replace_device(r"\device\harddiskvolume3\a.exe", &d), r"C:\a.exe");
        assert_eq!(replace_device("Registry", &d), "Registry");
    }

    #[test]
    fn programs_of_commands() {
        assert_eq!(split_program(r#""C:\A b\c.exe" /x"#), r"C:\A b\c.exe");
        assert_eq!(split_program(r"C:\A b\c.EXE -min"), r"C:\A b\c.EXE");
        assert_eq!(split_program("rundll32 x,y"), "rundll32");
    }

    #[test]
    fn windows_own_file_has_a_name_and_a_picture() {
        let e = r"C:\Windows\explorer.exe";
        assert!(file(e).company.contains("Microsoft"));
        assert!(load_icon(e) && icon(e).is_some());
    }
}
