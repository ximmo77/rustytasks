//! RustyTasks in the place of Windows' own Task Manager: a key combination, at first Ctrl+Shift+Esc, and an entry in the Start menu. Both are off until the user turns
//! them on, and turning them off leaves nothing behind. Windows' app itself is not changed.
//!
//! Ctrl+Shift+Esc belongs to Windows, so a small process (`--hotkey`) looks for the chosen combination before Windows does. It keeps, stores
//! and sends nothing. While it does not run, the keys open Windows' Task Manager as before.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, IPersistFile};
use windows::Win32::System::Threading::{CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, SetEvent, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, Interface as _, w};
use windows_registry::CURRENT_USER;

use crate::keys::Keys;

pub const ARG: &str = "--hotkey";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "RustyTasks";
/// Exists while the hotkey process runs; set, it ends that process.
const STOP: windows_core::PCWSTR = w!("Local\\RustyTasks.hotkey.stop");

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

fn stored() -> Option<String> {
    CURRENT_USER.open(RUN).and_then(|k| k.get_string(NAME)).ok()
}

pub fn hotkey_on() -> bool {
    stored().is_some()
}

pub fn set_hotkey(on: bool) -> Result<(), String> {
    let k = CURRENT_USER.create(RUN).map_err(|e| e.message())?;
    stop();
    if !on {
        return k.remove_value(NAME).map_err(|e| e.message());
    }
    k.set_string(NAME, format!("\"{}\" {ARG}", exe()?.display())).map_err(|e| e.message())?;
    start()
}

/// With the app: the helper runs again if it ended, and the entry follows a program that was moved.
/// Another copy of the program that is still there keeps the entry and its helper.
pub fn refresh() {
    let Ok(me) = exe() else { return };
    let Some(of) = stored().as_deref().and_then(program) else { return };
    // (what fails here shows when the user turns the switch)
    let _ = if of == me {
        start()
    } else if !of.exists() {
        set_hotkey(true)
    } else {
        Ok(())
    };
}

/// The program of a stored command.
fn program(command: &str) -> Option<PathBuf> {
    command.strip_prefix('"')?.split_once('"').map(|c| PathBuf::from(c.0))
}

fn start() -> Result<(), String> {
    Command::new(exe()?).arg(ARG).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Ends the helper and waits until it is gone, so that a new one can take its place.
fn stop() {
    unsafe {
        for _ in 0..40 {
            let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, STOP) else { return };
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
}

// ------------------------------------------------------------ the hotkey process

static PRESSED: OnceLock<Sender<()>> = OnceLock::new();

/// Read once: a new choice starts a new helper.
static KEYS: OnceLock<Keys> = OnceLock::new();

unsafe extern "system" fn hook(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && matches!(what.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            let key = (*(data.0 as *const KBDLLHOOKSTRUCT)).vkCode;
            let down = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
            // (exactly these: with one more key it is someone else's; AltGr counts as Ctrl+Alt in Windows, but it writes characters)
            let now = || Keys { ctrl: down(VK_CONTROL), shift: down(VK_SHIFT), alt: down(VK_MENU), win: down(VK_LWIN) || down(VK_RWIN), key };
            if let Some(k) = KEYS.get().filter(|k| k.key == key && **k == now() && !down(VK_RMENU)) {
                if k.win || k.alt {
                    // Windows opens Start (or a program its menu) when the key goes up with no other seen: this one means nothing to anyone
                    let blank = |flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: flags, ..Default::default() } } };
                    SendInput(&[blank(KEYBD_EVENT_FLAGS(0)), blank(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
                }
                if let Some(p) = PRESSED.get() {
                    let _ = p.send(());
                }
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, what, data)
    }
}

fn process_name(h: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut path, mut n) = ([0u16; 1024], 1024);
        let got = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows_core::PWSTR(path.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        got.ok()?;
        String::from_utf16_lossy(&path[..n as usize]).rsplit('\\').next().map(str::to_lowercase)
    }
}

/// The app's window. By its program too: a folder window may have the same title.
fn window() -> Option<HWND> {
    let me = exe().ok()?.file_name()?.to_string_lossy().to_lowercase();
    let mut last = None;
    loop {
        let h = unsafe { FindWindowExW(None, last, None, w!("RustyTasks")) }.ok()?;
        last = Some(h);
        if process_name(h).as_ref() == Some(&me) {
            return Some(h);
        }
    }
}

/// The open window comes to the front else the app starts.
fn show() {
    unsafe {
        if let Some(h) = window() {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
        } else if let Ok(exe) = exe()
            && let Ok(c) = Command::new(exe).spawn()
        {
            let _ = AllowSetForegroundWindow(c.id());
        }
    }
}

pub fn run() {
    unsafe {
        let Ok(end) = CreateEventW(None, true, false, STOP) else { return };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return; // (one is enough)
        }
        let _ = KEYS.set(crate::prefs::get().keys);
        let (tx, rx) = channel();
        let _ = PRESSED.set(tx);
        // (not in the hook: Windows drops a hook that takes long)
        std::thread::spawn(move || {
            for () in rx {
                show();
                // (a held key repeats: one window)
                std::thread::sleep(std::time::Duration::from_millis(600));
            }
        });
        let end = end.0 as usize;
        std::thread::spawn(move || {
            if WaitForSingleObject(windows::Win32::Foundation::HANDLE(end as *mut _), INFINITE) == WAIT_OBJECT_0 {
                std::process::exit(0);
            }
        });
        let Ok(_hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) else { return };
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

// ------------------------------------------------------------ the Start menu

fn link() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs\RustyTasks.lnk"))
}

pub fn in_start() -> bool {
    link().is_some_and(|l| l.exists())
}

pub fn set_start(on: bool) -> Result<(), String> {
    let path = link().ok_or("no Start menu folder")?;
    if !on {
        return std::fs::remove_file(path).map_err(|e| e.to_string());
    }
    let exe = exe()?;
    let make = || unsafe {
        // (the window's thread has COM already)
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL)?;
        l.SetPath(&HSTRING::from(exe.as_path()))?;
        if let Some(d) = exe.parent() {
            l.SetWorkingDirectory(&HSTRING::from(d))?;
        }
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(path.as_path()), true)
    };
    make().map_err(|e: windows_core::Error| e.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_of_a_command() {
        assert_eq!(program(r#""C:\a b\c.exe" --hotkey keys"#), Some(PathBuf::from(r"C:\a b\c.exe")));
        assert_eq!(program(""), None);
    }
}
