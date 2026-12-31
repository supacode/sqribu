//! Lends the app to what scripts call.
//!
//! Lua keeps the functions that it is given for as long as it likes, so they can't
//! borrow the app. While a script runs it is lent instead, and each function asks
//! for it with [`with`].

use std::{cell::Cell, ptr};

use super::super::App;

thread_local! {
    static LENT: Cell<*mut App> = const { Cell::new(ptr::null_mut()) };
}

/// Puts back what was lent before, also if something panics.
struct Restore(*mut App);

impl Drop for Restore {
    fn drop(&mut self) {
        LENT.set(self.0);
    }
}

/// Runs something that may ask for the app.
pub(super) fn lend<R>(app: &mut App, run: impl FnOnce() -> R) -> R {
    let _restore = Restore(LENT.replace(app));
    run()
}

/// Does something to the app that was lent. What is in here must not call into
/// Lua, as a script could ask for the app again; that is an error.
pub(super) fn with<R>(use_it: impl FnOnce(&mut App) -> mlua::Result<R>) -> mlua::Result<R> {
    let app = LENT.replace(ptr::null_mut());
    if app.is_null() {
        return Err(mlua::Error::runtime("The app can't be used from here."));
    }
    let _restore = Restore(app);
    // SAFETY: `lend` has a mutable borrow of the app for as long as the pointer is
    // there, which its closure can't use otherwise. There is only one reference made
    // of it at a time, as the pointer is gone until this one ends.
    let app = unsafe { &mut *app };
    if app.scripts.signals.watch.ends.take() {
        return Err(mlua::Error::runtime("Stopped"));
    }
    let result = use_it(app);
    app.notice_events_of_script();
    result
}
