//! Asks for one line of text in a native dialog (template 200 in app.rc), so keyboard, clipboard, input
//! methods and screen readers work: the gadget center itself is drawn and has no text fields.
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::WindowsAndMessaging::*;

const LABEL: i32 = 100;
const EDIT: i32 = 101;
const EM_SETPASSWORDCHAR: u32 = 0xCC;
const EM_SETLIMITTEXT: u32 = 0xC5;

struct Ask<'a> {
    label: &'a str,
    text: String,
    secret: bool,
    max: usize,
    back: HBRUSH,
    field: HBRUSH,
}

/// None if cancelled. `text` is the initial value; `secret` hides what is typed.
pub fn text(owner: Option<HWND>, label: &str, text: &str, secret: bool, max: usize) -> Option<String> {
    unsafe {
        let mut a = Ask { label, text: text.into(), secret, max, back: CreateSolidBrush(COLORREF(0x26211F)), field: CreateSolidBrush(COLORREF(0x3A3330)) };
        let hinst = GetModuleHandleW(None).ok()?;
        let r = DialogBoxParamW(Some(hinst.into()), PCWSTR(200 as _), owner, Some(proc), LPARAM(&mut a as *mut Ask as isize));
        let _ = DeleteObject(a.back.into());
        let _ = DeleteObject(a.field.into());
        (r == 1).then_some(a.text)
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> isize {
    unsafe {
        if m == WM_INITDIALOG {
            SetWindowLongPtrW(h, GWLP_USERDATA, lp.0);
            let a = &*(lp.0 as *const Ask);
            let dark = 1i32;
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const i32 as _, 4);
            let _ = SetDlgItemTextW(h, LABEL, &HSTRING::from(a.label));
            SendDlgItemMessageW(h, EDIT, EM_SETLIMITTEXT, WPARAM(a.max), LPARAM(0));
            if a.secret {
                SendDlgItemMessageW(h, EDIT, EM_SETPASSWORDCHAR, WPARAM('●' as usize), LPARAM(0));
            }
            let _ = SetDlgItemTextW(h, EDIT, &HSTRING::from(&a.text));
            for id in [1, 2, EDIT] {
                if let Ok(c) = GetDlgItem(Some(h), id) {
                    let _ = SetWindowTheme(c, if id == EDIT { w!("DarkMode_CFD") } else { w!("DarkMode_Explorer") }, None);
                }
            }
            return 1; // Windows focuses the field, the first control that takes input
        }
        let a = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Ask;
        if a.is_null() {
            return 0;
        }
        match m {
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
                let dc = HDC(wp.0 as _);
                let field = m == WM_CTLCOLOREDIT;
                SetTextColor(dc, COLORREF(0xF2F2F2));
                SetBkColor(dc, COLORREF(if field { 0x3A3330 } else { 0x26211F }));
                (if field { (*a).field } else { (*a).back }).0 as isize
            }
            WM_COMMAND => {
                let id = (wp.0 & 0xFFFF) as i32;
                if id == IDOK.0 {
                    let mut buf = vec![0u16; (*a).max + 1];
                    let n = GetDlgItemTextW(h, EDIT, &mut buf) as usize;
                    (*a).text = String::from_utf16_lossy(&buf[..n]).trim().to_string();
                }
                if id == IDOK.0 || id == IDCANCEL.0 {
                    let _ = EndDialog(h, (id == IDOK.0) as isize);
                }
                0
            }
            _ => 0,
        }
    }
}
