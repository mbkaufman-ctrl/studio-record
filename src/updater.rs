//! In-app updates through Sparkle (https://sparkle-project.org).
//!
//! Release builds carry `Contents/Frameworks/Sparkle.framework`, a feed URL
//! and an EdDSA public key (see `scripts/bundle-macos.sh` and RELEASING.md).
//! Sparkle is loaded at run time rather than linked, so development builds and
//! `cargo run` work without it: no framework or no key means no updater.
//!
//! Studio Record must never interrupt a lecture. While a recording is running
//! or being written, or the camera output is live:
//! - scheduled background checks are refused, so no update window appears
//!   on a shared screen (a check the user asks for still runs);
//! - an accepted update waits to install and relaunch until the studio is
//!   idle again.
//!
//! Sparkle asks once per update whether to postpone the relaunch. We always
//! say yes and hand the go-ahead back from the next idle frame, which also
//! gives the app a moment to save its settings first.

use block2::{Block, RcBlock};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSBundle, NSError, NSObject, NSString};
use std::cell::{Cell, RefCell};

/// `SPUUpdateCheck` (Sparkle/SPUUpdateCheck.h).
const SPU_UPDATE_CHECK_UPDATES_IN_BACKGROUND: isize = 1;

struct DelegateState {
    busy: Cell<bool>,
    install: RefCell<Option<RcBlock<dyn Fn()>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "StudioRecordUpdaterDelegate"]
    #[ivars = DelegateState]
    struct Delegate;

    impl Delegate {
        /// `-[SPUUpdaterDelegate updater:mayPerformUpdateCheck:error:]`
        #[unsafe(method(updater:mayPerformUpdateCheck:error:))]
        fn may_perform_update_check(&self, _updater: &AnyObject, check: isize, error: *mut *mut NSError) -> bool {
            may_check(self.ivars(), check, error)
        }

        /// `-[SPUUpdaterDelegate updater:shouldPostponeRelaunchForUpdate:untilInvokingBlock:]`
        #[unsafe(method(updater:shouldPostponeRelaunchForUpdate:untilInvokingBlock:))]
        fn should_postpone_relaunch(&self, _updater: &AnyObject, _item: &AnyObject, install: &Block<dyn Fn()>) -> bool {
            postpone(self.ivars(), install)
        }
    }
);

/// Refuses scheduled checks while busy. A check the user asked for runs.
fn may_check(state: &DelegateState, check: isize, error: *mut *mut NSError) -> bool {
    if check != SPU_UPDATE_CHECK_UPDATES_IN_BACKGROUND || !state.busy.get() {
        return true;
    }
    if !error.is_null() {
        let domain = NSString::from_str("org.studiorecord.updates.busy");
        let err = unsafe { NSError::errorWithDomain_code_userInfo(&domain, 1, None) };
        unsafe { *error = Retained::autorelease_ptr(err) };
    }
    false
}

/// Holds the install until [`Updater::tick`] reports an idle frame.
fn postpone(state: &DelegateState, install: &Block<dyn Fn()>) -> bool {
    *state.install.borrow_mut() = Some(install.copy());
    true
}

pub struct Updater {
    controller: Retained<AnyObject>,
    delegate: Retained<Delegate>,
}

impl Updater {
    /// Starts Sparkle when this is a release build that carries it.
    pub fn start(marker: MainThreadMarker) -> Option<Self> {
        if !crate::macapp::is_bundled() {
            return None;
        }
        let main = NSBundle::mainBundle();
        for key in ["SUFeedURL", "SUPublicEDKey"] {
            let value = main.objectForInfoDictionaryKey(&NSString::from_str(key))?;
            let value = value.downcast::<NSString>().ok()?;
            if value.to_string().trim().is_empty() {
                return None;
            }
        }
        let framework = main.privateFrameworksPath()?.to_string() + "/Sparkle.framework";
        let sparkle = NSBundle::bundleWithPath(&NSString::from_str(&framework))?;
        if !unsafe { sparkle.load() } {
            log::warn!("couldn't load {framework}");
            return None;
        }
        let class = AnyClass::get(c"SPUStandardUpdaterController")?;

        let delegate = Delegate::alloc(marker).set_ivars(DelegateState { busy: Cell::new(false), install: RefCell::new(None) });
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        // Sparkle keeps only a weak reference to the delegate; `Updater` owns it.
        let controller: Allocated<AnyObject> = unsafe { msg_send![class, alloc] };
        let controller: Option<Retained<AnyObject>> = unsafe {
            msg_send![
                controller,
                initWithStartingUpdater: true,
                updaterDelegate: &*delegate,
                userDriverDelegate: Option::<&AnyObject>::None
            ]
        };
        Some(Self { controller: controller?, delegate })
    }

    /// Opens Sparkle's "Check for Updates" window.
    pub fn check_now(&self) {
        let _: () = unsafe { msg_send![&self.controller, checkForUpdates: Option::<&AnyObject>::None] };
    }

    /// Called every frame with whether the studio is recording, finishing a
    /// recording or live. Returns true when an update is ready to install and
    /// the caller should save its state and then call [`Updater::install`].
    pub fn tick(&self, busy: bool) -> bool {
        self.delegate.ivars().busy.set(busy);
        !busy && self.delegate.ivars().install.borrow().is_some()
    }

    /// Lets Sparkle replace the app and relaunch it.
    pub fn install(&self) {
        let install = self.delegate.ivars().install.borrow_mut().take();
        if let Some(install) = install {
            install.call(());
        }
    }
}
