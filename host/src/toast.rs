//! Modern Windows notifications (toasts). Tray "balloon" notifications are not shown on some
//! Windows 11 builds, toasts are. A desktop app needs an AppUserModelID that Windows knows:
//! it is registered under HKCU\Software\Classes\AppUserModelId with a name and an icon.
use windows::core::{Ref, HSTRING, IInspectable};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

pub const AUMID: &str = "DeskGadgets.App";
const ICON: &[u8] = include_bytes!("../assets/icon.png");

/// Gives this process its identity and registers it (name + icon) so its toasts are shown.
pub fn register() {
    let icon = crate::data_dir().join("icon.png");
    let _ = std::fs::create_dir_all(crate::data_dir());
    if std::fs::read(&icon).ok().as_deref() != Some(ICON) {
        let _ = std::fs::write(&icon, ICON);
    }
    let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{AUMID}"));
    let set = |name: &HSTRING, value: &str| {
        let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let _ = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, name, REG_SZ.0, Some(v.as_ptr() as _), (v.len() * 2) as u32) };
    };
    set(&HSTRING::from("DisplayName"), "DeskGadgets");
    set(&HSTRING::from("IconUri"), &icon.display().to_string());
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(AUMID)) };
}

/// Shows a toast; `on_click` runs on a Windows thread pool thread when the user clicks it.
/// Keep the returned toast alive for as long as the click should be handled.
/// `from` (may be empty) is shown in small print: which gadget sent it.
pub fn show(title: &str, text: &str, from: &str, on_click: impl Fn() + Send + Sync + 'static) -> windows::core::Result<ToastNotification> {
    let from = if from.is_empty() { String::new() } else { format!("<text placement=\"attribution\">{}</text>", escape(from)) };
    let xml = format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text>{from}</binding></visual></toast>",
        escape(title), escape(text)
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    toast.Activated(&TypedEventHandler::new(move |_: Ref<ToastNotification>, _: Ref<IInspectable>| {
        on_click();
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)?;
    Ok(toast)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    #[test]
    fn escapes_xml() {
        assert_eq!(super::escape("a<b> & \"c\""), "a&lt;b&gt; &amp; &quot;c&quot;");
    }
}
