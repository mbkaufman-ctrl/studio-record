//! Which app is the call: the one listening to Studio Record's virtual
//! microphone. Its own sound is recorded but never sent back into the call,
//! so participants don't hear themselves, whatever the call app is.

/// A process that reads from the call microphone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub pid: i32,
    pub bundle: String,
}

/// A running app: process ID, bundle ID and display name.
#[derive(Clone, Debug)]
pub struct RunningApp {
    pub pid: i32,
    pub bundle: String,
    pub name: String,
}

/// The apps that make up the call app. A call app often listens and plays
/// through helper processes (`com.google.Chrome.helper`, an installed web
/// app such as `com.microsoft.edgemac.app.…`), so the call is the whole app
/// family that shares the listener's bundle ID.
pub fn family(apps: &[RunningApp], listener: &Listener) -> Vec<usize> {
    let matches = |base: &str, bundle: &str| {
        !base.is_empty() && (bundle == base || bundle.strip_prefix(base).is_some_and(|rest| rest.starts_with('.')))
    };
    let mut base = None;
    let parts: Vec<&str> = listener.bundle.split('.').filter(|part| !part.is_empty()).collect();
    for len in (2..=parts.len()).rev() {
        let candidate = parts[..len].join(".");
        if apps.iter().any(|app| matches(&candidate, &app.bundle)) {
            base = Some(candidate);
            break;
        }
    }
    apps.iter().enumerate()
        .filter(|(_, app)| app.pid == listener.pid || base.as_deref().is_some_and(|base| matches(base, &app.bundle)))
        .map(|(index, _)| index)
        .collect()
}

/// A short name for the call app, for the Live button: an installed web app
/// (Google Meet) wins over its browser, and vendor names are dropped.
pub fn short_name(apps: &[RunningApp], family: &[usize]) -> Option<String> {
    let members: Vec<&RunningApp> = family.iter().filter_map(|&index| apps.get(index)).collect();
    let web_apps: Vec<&&RunningApp> = members.iter().filter(|app| app.bundle.contains(".app.")).collect();
    let app = if web_apps.len() == 1 {
        web_apps[0]
    } else {
        members.iter().min_by_key(|app| app.bundle.len())?
    };
    let mut name = app.name.trim();
    if name.eq_ignore_ascii_case("zoom.us") {
        return Some("Zoom".into());
    }
    for vendor in ["Google ", "Microsoft ", "Cisco ", "Apple "] {
        if let Some(rest) = name.strip_prefix(vendor).filter(|rest| !rest.trim().is_empty()) {
            name = rest.trim();
        }
    }
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Listener;
    use std::ffi::c_void;

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }

    const fn code(tag: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*tag)
    }

    const SYSTEM: u32 = 1;
    const GLOBAL: u32 = code(b"glob");
    const INPUT: u32 = code(b"inpt");
    const DEVICES: u32 = code(b"dev#");
    const NAME: u32 = code(b"lnam");
    const PROCESSES: u32 = code(b"prs#");
    const PID: u32 = code(b"ppid");
    const BUNDLE: u32 = code(b"pbid");
    const PROCESS_DEVICES: u32 = code(b"pdv#");
    const RUNNING_INPUT: u32 = code(b"piri");

    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyDataSize(id: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32) -> i32;
        fn AudioObjectGetPropertyData(id: u32, address: *const Address, qualifier_size: u32, qualifier: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(string: *const c_void, buffer: *mut u8, size: isize, encoding: u32) -> u8;
        fn CFRelease(object: *const c_void);
    }

    fn ids(object: u32, selector: u32, scope: u32) -> Vec<u32> {
        let address = Address { selector, scope, element: 0 };
        let mut size = 0u32;
        if unsafe { AudioObjectGetPropertyDataSize(object, &address, 0, std::ptr::null(), &mut size) } != 0 || size == 0 {
            return Vec::new();
        }
        let mut list = vec![0u32; size as usize / 4];
        if unsafe { AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, list.as_mut_ptr().cast()) } != 0 {
            return Vec::new();
        }
        list.truncate(size as usize / 4);
        list
    }

    fn number<T: Copy + Default>(object: u32, selector: u32) -> Option<T> {
        let address = Address { selector, scope: GLOBAL, element: 0 };
        let mut value = T::default();
        let mut size = std::mem::size_of::<T>() as u32;
        let status = unsafe { AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, (&mut value as *mut T).cast()) };
        (status == 0).then_some(value)
    }

    fn string(object: u32, selector: u32) -> String {
        let address = Address { selector, scope: GLOBAL, element: 0 };
        let mut value: *const c_void = std::ptr::null();
        let mut size = std::mem::size_of::<*const c_void>() as u32;
        let status = unsafe { AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, (&mut value as *mut *const c_void).cast()) };
        if status != 0 || value.is_null() {
            return String::new();
        }
        let mut buffer = [0u8; 512];
        // kCFStringEncodingUTF8
        let ok = unsafe { CFStringGetCString(value, buffer.as_mut_ptr(), buffer.len() as isize, 0x0800_0100) };
        unsafe { CFRelease(value) };
        if ok == 0 {
            return String::new();
        }
        std::ffi::CStr::from_bytes_until_nul(&buffer).map(|text| text.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// Processes other than Studio Record that are reading from the device
    /// named `device` right now (macOS 14 or later; empty before that).
    pub fn listeners(device: &str) -> Vec<Listener> {
        let targets: Vec<u32> = ids(SYSTEM, DEVICES, GLOBAL).into_iter()
            .filter(|&id| string(id, NAME) == device)
            .collect();
        if targets.is_empty() {
            return Vec::new();
        }
        let me = std::process::id() as i32;
        ids(SYSTEM, PROCESSES, GLOBAL).into_iter().filter_map(|process| {
            let pid = number::<i32>(process, PID)?;
            if pid == me || number::<u32>(process, RUNNING_INPUT) != Some(1) {
                return None;
            }
            ids(process, PROCESS_DEVICES, INPUT).iter().any(|id| targets.contains(id))
                .then(|| Listener { pid, bundle: string(process, BUNDLE) })
        }).collect()
    }
}

#[cfg(target_os = "macos")]
pub use mac::listeners;

#[cfg(not(target_os = "macos"))]
pub fn listeners(_device: &str) -> Vec<Listener> {
    Vec::new()
}

/// The running apps, for matching the call app's family by bundle ID.
#[cfg(target_os = "macos")]
pub fn running_apps() -> Vec<RunningApp> {
    objc2::rc::autoreleasepool(|_| {
        let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
        workspace.runningApplications().iter().map(|app| RunningApp {
            pid: app.processIdentifier(),
            bundle: app.bundleIdentifier().map(|id| id.to_string()).unwrap_or_default(),
            name: app.localizedName().map(|name| name.to_string()).unwrap_or_default(),
        }).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(pid: i32, bundle: &str, name: &str) -> RunningApp {
        RunningApp { pid, bundle: bundle.into(), name: name.into() }
    }

    fn apps() -> Vec<RunningApp> {
        vec![
            app(10, "com.microsoft.edgemac", "Microsoft Edge"),
            app(11, "com.microsoft.edgemac.app.kjgfgldnnfoeklkmfkjfagphfepbbdan", "Google Meet"),
            app(20, "us.zoom.xos", "zoom.us"),
            app(30, "com.microsoft.teams2", "Microsoft Teams"),
            app(40, "com.google.Chrome", "Google Chrome"),
            app(50, "net.whatsapp.WhatsApp", "WhatsApp"),
        ]
    }

    #[test]
    fn a_helper_listening_names_its_whole_app() {
        let apps = apps();
        let meet = family(&apps, &Listener { pid: 99, bundle: "com.microsoft.edgemac.helper".into() });
        assert_eq!(meet, vec![0, 1]);
        assert_eq!(short_name(&apps, &meet).as_deref(), Some("Meet"));
        let zoom = family(&apps, &Listener { pid: 98, bundle: "us.zoom.CptHost".into() });
        assert_eq!(zoom, vec![2]);
        assert_eq!(short_name(&apps, &zoom).as_deref(), Some("Zoom"));
    }

    #[test]
    fn the_call_app_is_matched_by_bundle_and_process() {
        let apps = apps();
        let teams = family(&apps, &Listener { pid: 30, bundle: "com.microsoft.teams2".into() });
        assert_eq!(teams, vec![3]);
        assert_eq!(short_name(&apps, &teams).as_deref(), Some("Teams"));
        let chrome = family(&apps, &Listener { pid: 7, bundle: "com.google.Chrome.helper".into() });
        assert_eq!(chrome, vec![4]);
        assert_eq!(short_name(&apps, &chrome).as_deref(), Some("Chrome"));
        let whatsapp = family(&apps, &Listener { pid: 50, bundle: String::new() });
        assert_eq!(whatsapp, vec![5]);
        assert_eq!(short_name(&apps, &whatsapp).as_deref(), Some("WhatsApp"));
    }

    #[test]
    fn an_unknown_listener_excludes_nothing_else() {
        let apps = apps();
        assert!(family(&apps, &Listener { pid: 1, bundle: "org.example.recorder".into() }).is_empty());
        assert!(family(&apps, &Listener { pid: 1, bundle: String::new() }).is_empty());
    }
}

#[cfg(all(test, target_os = "macos"))]
mod live {
    /// Run with something reading BlackHole 2ch.
    #[test]
    #[ignore]
    fn finds_the_app_listening_to_blackhole() {
        let found = super::listeners("BlackHole 2ch");
        println!("listeners: {found:?}");
        let apps = super::running_apps();
        for listener in &found {
            let family = super::family(&apps, listener);
            println!("family {:?} name {:?}", family.iter().map(|&i| &apps[i].bundle).collect::<Vec<_>>(), super::short_name(&apps, &family));
        }
        assert!(!found.is_empty());
    }
}
