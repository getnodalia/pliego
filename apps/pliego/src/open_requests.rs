//! Documents the file manager asks the running Pliego to open, and the macOS quit event.
//!
//! Finder double-clicks, Open With, drops on the Dock icon and `open -a Pliego brochure.idml`
//! reach macOS apps as a `kAEOpenDocuments` Apple event rather than as arguments, and on Linux and
//! Windows a second launch that only names files should open them in the window already running
//! instead of starting another. Both arrive through `nodalia-open` (nodalia-design), the one
//! mechanism every Nodalia app shares; its Objective-C interop is isolated in that crate, so this
//! workspace keeps `unsafe` forbidden.

use nodalia_open::{Inbox, Request};
use pliego_ui_egui::DesignApp;

/// The documents still queued: those that arrived after the window's last frame.
pub fn queued(inbox: &Inbox) -> Vec<String> {
    inbox
        .drain()
        .into_iter()
        .flat_map(|e| if let Request::Open(paths) = e { paths } else { Vec::new() })
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// Hand the documents that arrived since the last frame to the app, which opens them as File ›
/// Open does once its window is ready, and return them; a quit request (Dock › Quit) closes the
/// window, as its close button does.
pub fn poll(inbox: &Inbox, app: &mut DesignApp, ctx: &egui::Context) -> Vec<String> {
    let mut documents = Vec::new();
    for e in inbox.drain() {
        match e {
            Request::Open(paths) => documents.extend(paths.into_iter().map(|p| p.to_string_lossy().into_owned())),
            Request::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }
    app.open_documents_later(documents.iter().cloned());
    documents
}
