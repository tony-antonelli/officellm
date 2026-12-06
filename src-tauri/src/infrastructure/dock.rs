use std::path::PathBuf;

use tauri::AppHandle;

use crate::domain::catalog::Recent;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const DOCK_LIMIT: usize = 10;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, PartialEq)]
pub enum DockTarget {
    Package(PathBuf),
    Folder(String),
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn entries(list: Vec<Recent>) -> Vec<Recent> {
    list.into_iter()
        .filter(|r| r.exists)
        .take(DOCK_LIMIT)
        .collect()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn label(r: &Recent) -> String {
    if !r.name.trim().is_empty() {
        return r.name.clone();
    }
    let path = if r.package.is_empty() {
        &r.path
    } else {
        &r.package
    };
    std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.clone())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn target(r: &Recent) -> DockTarget {
    if r.package.is_empty() {
        DockTarget::Folder(r.path.clone())
    } else {
        DockTarget::Package(PathBuf::from(&r.package))
    }
}

#[cfg(target_os = "macos")]
fn recent(app: &AppHandle) -> Vec<Recent> {
    use tauri::Manager;
    app.try_state::<crate::commands::AppState>()
        .map(|s| entries(s.projects.list_recent()))
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn open(app: &AppHandle, r: &Recent) {
    match target(r) {
        DockTarget::Package(p) => crate::open_packages(app, vec![p]),
        DockTarget::Folder(path) => {
            let _ = tauri::Emitter::emit(
                app,
                super::app_ui::APP_ACTION_EVENT,
                serde_json::json!({ "type": "open", "path": path }),
            );
            crate::focus_main(app);
        }
    }
}

#[cfg(target_os = "macos")]
pub fn install(app: &AppHandle) {
    mac::install(app);
}

#[cfg(not(target_os = "macos"))]
pub fn install(_app: &AppHandle) {}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::ffi::c_char;
    use std::sync::OnceLock;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Imp, NSObject, Sel};
    use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
    use objc2_foundation::NSString;
    use tauri::AppHandle;

    use crate::domain::catalog::Recent;

    static APP: OnceLock<AppHandle> = OnceLock::new();

    thread_local! {
        static SHOWN: RefCell<Vec<Recent>> = const { RefCell::new(Vec::new()) };
        static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "OfficeLLMDockTarget"]
        struct Target;

        impl Target {
            #[unsafe(method(openRecent:))]
            fn open_recent(&self, sender: &NSMenuItem) {
                let picked = SHOWN.with(|s| {
                    usize::try_from(sender.tag())
                        .ok()
                        .and_then(|i| s.borrow().get(i).cloned())
                });
                if let (Some(app), Some(r)) = (APP.get(), picked) {
                    super::open(app, &r);
                }
            }
        }
    );

    impl Target {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(());
            unsafe { msg_send![super(this), init] }
        }
    }

    fn target(mtm: MainThreadMarker) -> Retained<Target> {
        TARGET.with(|t| {
            t.borrow_mut()
                .get_or_insert_with(|| Target::new(mtm))
                .clone()
        })
    }

    fn item(mtm: MainThreadMarker, title: &str, action: Option<Sel>) -> Retained<NSMenuItem> {
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                action,
                &NSString::from_str(""),
            )
        }
    }

    fn build(mtm: MainThreadMarker) -> Option<Retained<NSMenu>> {
        let app = APP.get()?;
        let list = super::recent(app);
        if list.is_empty() {
            SHOWN.with(|s| s.borrow_mut().clear());
            return None;
        }
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let header = item(mtm, &tr!("Dự án gần đây", "Recent Projects"), None);
        header.setEnabled(false);
        menu.addItem(&header);
        let target = target(mtm);
        for (i, r) in list.iter().enumerate() {
            let entry = item(mtm, &super::label(r), Some(sel!(openRecent:)));
            unsafe { entry.setTarget(Some(&target)) };
            entry.setTag(i as isize);
            entry.setIndentationLevel(1);
            entry.setEnabled(true);
            menu.addItem(&entry);
        }
        SHOWN.with(|s| *s.borrow_mut() = list);
        Some(menu)
    }

    unsafe extern "C-unwind" fn dock_menu(
        _this: *mut AnyObject,
        _cmd: Sel,
        _sender: *mut AnyObject,
    ) -> *mut NSMenu {
        let Some(mtm) = MainThreadMarker::new() else {
            return std::ptr::null_mut();
        };
        match build(mtm) {
            Some(menu) => Retained::autorelease_return(menu),
            None => std::ptr::null_mut(),
        }
    }

    pub fn install(app: &AppHandle) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if APP.set(app.clone()).is_err() {
            return;
        }
        let ns_app = NSApplication::sharedApplication(mtm);
        let Some(delegate) = ns_app.delegate() else {
            return;
        };
        let obj: &AnyObject = delegate.as_ref();
        let cls = obj.class() as *const AnyClass as *mut AnyClass;
        let imp: Imp = unsafe {
            std::mem::transmute::<
                unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut NSMenu,
                Imp,
            >(dock_menu)
        };
        let types = c"@@:@".as_ptr() as *const c_char;
        unsafe {
            objc2::ffi::class_addMethod(cls, sel!(applicationDockMenu:), imp, types);
            ns_app.setDelegate(None);
            ns_app.setDelegate(Some(&delegate));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recent(name: &str, path: &str, package: &str, exists: bool) -> Recent {
        Recent {
            name: name.into(),
            path: path.into(),
            package: package.into(),
            exists,
            ..Default::default()
        }
    }

    #[test]
    fn entries_skip_missing_and_cap_at_limit() {
        let mut list = vec![recent("Gone", "/gone", "", false)];
        list.extend((0..15).map(|i| recent(&format!("P{i}"), &format!("/p{i}"), "", true)));
        let shown = entries(list);
        assert_eq!(shown.len(), DOCK_LIMIT);
        assert_eq!(shown[0].name, "P0");
        assert!(shown.iter().all(|r| r.exists));
    }

    #[test]
    fn label_falls_back_to_file_stem() {
        assert_eq!(label(&recent("Báo cáo", "/a/b", "", true)), "Báo cáo");
        assert_eq!(label(&recent(" ", "/a/thesis", "", true)), "thesis");
        assert_eq!(label(&recent("", "/w/x", "/d/Report.oflm", true)), "Report");
    }

    #[test]
    fn target_prefers_package_file() {
        assert_eq!(
            target(&recent("A", "/w/a", "/d/a.oflm", true)),
            DockTarget::Package(PathBuf::from("/d/a.oflm"))
        );
        assert_eq!(
            target(&recent("A", "/w/a", "", true)),
            DockTarget::Folder("/w/a".into())
        );
    }
}
