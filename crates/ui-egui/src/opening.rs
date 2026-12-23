//! Opening a document without stopping the window: a real book takes seconds to read. The file is
//! read on another thread while a small window says which one and for how long; Cancel (or Escape)
//! gives the app back at once, and what was read is dropped.

use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::Duration;

use pliego_engine::cmd::{OpenedFile, read_document};
use pliego_engine::file_access;
use serde_json::{Value, json};

use crate::DesignApp;

/// Most files are read well within this, so they open with no progress window flashing by. Tests
/// wait for the file unless they are about the window.
pub(crate) const PATIENCE: Duration = if cfg!(test) { Duration::from_secs(60) } else { Duration::from_millis(120) };

type Read = Result<OpenedFile, String>;

/// A document being read.
pub(crate) struct Opening {
    path: String,
    /// The name shown.
    file: String,
    started_ms: f64,
    rx: Receiver<Read>,
}

/// Read `path` on a thread of its own; `None` where there are no threads.
fn read_apart(path: &str) -> Option<Receiver<Read>> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let path = path.to_string();
    // What this thread may read, that one may.
    let roots = file_access::current();
    let read = move || {
        let document = || read_document(&path).map_err(|e| e.to_string());
        // The command that opens a file turns a panic into an error; so does this.
        let r = std::panic::catch_unwind(|| match &roots {
            Some(_) => file_access::confine(roots.as_ref(), document),
            None => file_access::unconfined(document),
        });
        let _ = tx.send(r.unwrap_or_else(|_| Err(format!("{path}: reading the file stopped unexpectedly"))));
    };
    std::thread::Builder::new().name("pliego-open".into()).spawn(read).ok().map(|_| rx)
}

impl DesignApp {
    /// Open the document at `path`, called `file` in what is shown. A file that takes long goes on
    /// behind the progress window, and the answer is then null; one opened meanwhile waits its turn.
    pub(crate) fn open_document(&mut self, path: &str, file: String) -> Result<Value, String> {
        if self.opening.is_some() {
            self.os_documents.push(path.to_string());
            return Ok(Value::Null);
        }
        let Some(rx) = read_apart(path) else { return self.open_named_file("file.open", json!({"path": path}), file) };
        let opening = Opening { path: path.to_string(), file, started_ms: crate::now_ms(), rx };
        // With no patience at all, not even a file read by now is taken.
        let read = if self.open_patience.is_zero() { Err(RecvTimeoutError::Timeout) } else { opening.rx.recv_timeout(self.open_patience) };
        match read {
            Ok(read) => self.finish_opening(&opening, read),
            Err(RecvTimeoutError::Timeout) => {
                self.opening = Some(opening);
                Ok(Value::Null)
            }
            Err(RecvTimeoutError::Disconnected) => self.finish_opening(&opening, Err(format!("{path}: reading the file stopped unexpectedly"))),
        }
    }

    /// Put a document that was read into the session, through `file.open` like any other.
    fn finish_opening(&mut self, o: &Opening, read: Read) -> Result<Value, String> {
        let r = match read {
            Ok(f) => {
                self.session.stage_opened(f);
                self.run("file.open", json!({"path": o.path}))
            }
            Err(e) => {
                self.status(e.clone());
                Err(e)
            }
        };
        self.report_opened("file.open", &o.file, &r);
        r
    }

    /// Open the document being read once it is ready.
    pub(crate) fn poll_opening(&mut self, ctx: &egui::Context) {
        let Some(o) = &self.opening else { return };
        let read = match o.rx.try_recv() {
            Ok(read) => read,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(format!("{}: reading the file stopped unexpectedly", o.path)),
        };
        if let Some(o) = self.opening.take()
            && let Err(e) = self.finish_opening(&o, read)
        {
            log::warn!("{}: {e}", o.path);
        }
        ctx.request_repaint();
    }

    /// The window over everything while a document is being read.
    pub(crate) fn opening_ui(&mut self, ctx: &egui::Context) {
        let Some(o) = &self.opening else { return };
        let lang = self.ui.language.as_str();
        let title = crate::i18n::tr(lang, "Opening {name}…").replace("{name}", &o.file);
        let seconds = ((crate::now_ms() - o.started_ms) / 1000.0).max(0.0);
        let mut cancel = false;
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(20.0);
        egui::Modal::new(egui::Id::unique("opening")).frame(frame).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(18.0));
                ui.add(egui::Label::new(title).truncate());
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.weak(format!("{seconds:.0} s"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel = ui.button(crate::i18n::tr(lang, "Cancel")).clicked();
                });
            });
        });
        if cancel || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.opening = None;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pliego_engine::Session;

    /// A document saved in the native format, with its path.
    fn saved(name: &str) -> String {
        let path = std::env::temp_dir().join(format!("pliego-opening-{}-{name}.pliego", std::process::id())).to_string_lossy().to_string();
        let mut s = Session::new();
        s.execute("file.new", &json!({})).unwrap();
        s.execute("file.save", &json!({"path": path})).unwrap();
        path
    }

    fn harness() -> egui_kittest::Harness<'static, DesignApp> {
        let mut app = DesignApp::new(Session::new(), Default::default());
        // Every file takes longer than this, so the window always shows.
        app.open_patience = Duration::ZERO;
        egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
            |ui, app: &mut DesignApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app,
        )
    }

    #[test]
    fn files_are_read_away_from_the_window_one_after_another() {
        let (a, b) = (saved("first"), saved("second"));
        let mut h = harness();
        h.run_steps(3);
        assert_eq!(h.state_mut().open_file("file.open", json!({"path": a})).unwrap(), Value::Null, "it answers before the file is read");
        assert_eq!(h.state_mut().open_file("file.open", json!({"path": b})).unwrap(), Value::Null);
        assert!(h.state().opening.is_some());
        for _ in 0..1000 {
            h.step();
            if h.state().opening.is_none() && h.state().os_documents.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let paths: Vec<_> = h.state().session.documents().iter().filter_map(|d| d.path.clone()).collect();
        assert_eq!(paths, [a.clone(), b.clone()]);
        assert_eq!(h.state().session.prefs.recent_files.first(), Some(&b), "it is a recent file");
        for p in [a, b] {
            std::fs::remove_file(p).ok();
        }
    }

    /// The folders automation may read bind the thread that reads the file too.
    #[test]
    fn a_file_outside_the_read_folders_is_refused() {
        let path = saved("outside");
        let inside = std::env::temp_dir().join(format!("pliego-opening-root-{}", std::process::id()));
        std::fs::create_dir_all(&inside).unwrap();
        let roots = file_access::AutomationRoots::new(&[&inside], &[]).unwrap();
        let mut app = DesignApp::new(Session::new(), Default::default());
        let r = file_access::confine(roots.as_ref(), || app.open_document(&path, "outside.pliego".into()));
        assert!(r.unwrap_err().contains("outside the read root"));
        assert!(app.session.documents().is_empty());
        std::fs::remove_file(path).ok();
        std::fs::remove_dir(inside).ok();
    }

    #[test]
    fn a_file_that_cannot_be_read_says_why() {
        let mut h = harness();
        h.run_steps(3);
        h.state_mut().open_file("file.open", json!({"path": "/nonexistent/missing.idml"})).unwrap();
        for _ in 0..1000 {
            h.step();
            if h.state().opening.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let d = h.state().ui.dialog.as_ref().expect("an alert");
        assert_eq!((d.id.as_str(), d.fields["file"].as_str()), ("alert", Some("missing.idml")));
    }

    #[test]
    fn the_window_says_what_is_opening_and_cancel_closes_it() {
        use egui_kittest::kittest::Queryable;
        let mut h = harness();
        h.run_steps(3);
        // A read that never answers.
        let (_tx, rx) = std::sync::mpsc::channel();
        h.state_mut().opening = Some(Opening { path: "/b/Big book.idml".into(), file: "Big book.idml".into(), started_ms: crate::now_ms(), rx });
        h.run_steps(3);
        h.get_by_label("Opening Big book.idml…");
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        assert!(h.state().opening.is_none());
        assert!(h.state().session.documents().is_empty());
    }
}
