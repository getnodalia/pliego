//! The AI assistant in the window: the suite's shared chat (`nodalia-assistant`, from
//! nodalia-design `packages/assistant`) working through the tools of Pliego's MCP server
//! (`pliego-mcp`), on the document that is on screen.
//!
//! The component draws the app bar's button, the panel and the Preferences page, keeps the
//! person's provider, model and key, and runs the loop with the model. The same tools answer the
//! person's own agents over `pliego --mcp` when they allowed it in Preferences.
//!
//! What the model may do is narrower than what the MCP server offers: it edits the open document
//! and looks at it, and never reads or writes files, drives the window or changes the person's
//! preferences. Every command runs with the file system sealed, and is one undo step.
//!
//! Desktop only: a browser build has no keychain and no sockets.

use std::sync::Arc;

use egui::Context;
use nodalia_assistant::{Assistant, Host, Image, Lang, ToolOutput, ToolSpec};
use pliego_engine::file_access::{self, AutomationRoots};
use pliego_mcp::Backend;
use serde_json::{Value, json};

use crate::DesignApp;
use crate::theme::Tokens;

/// The Preferences section that holds the assistant's choices.
pub const PAGE: &str = "assistant";

/// The MCP server's tools that only read or edit the open document.
const SHARED_TOOLS: &[&str] =
    &["list_commands", "execute", "batch", "inspect_document", "get_story", "set_story_text", "new_document", "render_page"];

/// Command families that leave the document: files, other books and libraries, data sources,
/// scripts, the person's preferences and the window.
const REFUSED: &[&str] = &["file.", "book.", "library.", "data.", "script.", "place.", "prefs.", "app.", "view.", "window.", "help.", "ui.", "tool."];
/// Single commands that reach a file on disk, or the history, which is the person's.
const REFUSED_COMMANDS: &[&str] = &[
    "links.relink",
    "links.relinkFolder",
    "links.update",
    "links.copyTo",
    "color.loadProfile",
    "style.load",
    "swatch.load",
    "swatch.save",
    "xml.loadDtd",
    "edit.undo",
    "edit.redo",
    "edit.cut",
    "edit.copy",
    "edit.paste",
    "edit.pasteInPlace",
    "edit.pasteSvg",
];
/// The commands of a refused family the assistant needs: a new document to lay out.
const ALLOWED_COMMANDS: &[&str] = &["file.new", "file.newSample"];

const GUIDE: &str = "You lay out pages in Pliego, a page layout app like a desktop publishing program. \
Coordinates are points in spread space (72 pt = 1 in). If no document is open, start one with new_document. \
Set margins, columns and facing pages to suit the piece, define paragraph and character styles instead of \
formatting text by hand, keep a consistent type scale and baseline, make frames with execute frame.create, \
use batch for related changes, find commands with list_commands (styles, swatches, tables, master pages, \
text flow, objects), and check your work with render_page before you say it is done: look for overset text, \
crowding and uneven spacing. You cannot open, save, export or place files; the person does that.";

/// The window's assistant. It is made on the first frame after [`DesignApp::enable_assistant`]:
/// making one reads the person's saved choices and asks the keychain, which tests, snapshots and
/// other hosts must not do.
#[derive(Default)]
pub struct Runtime {
    wanted: bool,
    assistant: Option<Assistant>,
}

/// The assistant's hands: the app as the control channel drives it.
pub struct Hands<'a> {
    app: &'a mut DesignApp,
    ctx: Context,
    lang: Lang,
}

impl Backend for Hands<'_> {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let (req, _reply) = crate::control::ControlRequest::new(method, params);
        let sealed = AutomationRoots::sealed();
        let (app, ctx) = (&mut *self.app, &self.ctx);
        let reply = match file_access::confine(Some(&sealed), || crate::control::handle(app, ctx, &req)) {
            crate::control::Outcome::Done(v) => v,
            crate::control::Outcome::Screenshot { .. } => return Err("screenshots are not available here".into()),
        };
        if reply.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(reply.get("result").cloned().unwrap_or(Value::Null))
        } else {
            Err(reply.get("error").and_then(Value::as_str).unwrap_or("the command failed").to_string())
        }
    }

    fn has_ui(&self) -> bool {
        true
    }

    fn write_file(&mut self, _path: &str, _bytes: &[u8]) -> Result<(), String> {
        Err("the assistant does not write files".into())
    }

    fn describe(&self) -> String {
        "the Pliego window".into()
    }
}

/// Why `command` may not run, if it may not.
fn refusal(command: &str) -> Option<String> {
    let refused = !ALLOWED_COMMANDS.contains(&command)
        && (REFUSED_COMMANDS.contains(&command)
            || REFUSED.iter().any(|p| command.starts_with(p))
            || crate::menus::UI_COMMANDS.iter().any(|c| c.0 == command));
    refused.then(|| format!("`{command}` is not available to the assistant: it works on the open document only"))
}

/// Why this tool call may not run, if it may not.
fn refused_call(tool: &str, input: &Value) -> Option<String> {
    match tool {
        "execute" => refusal(input.get("command").and_then(Value::as_str)?),
        "batch" => {
            // Both forms the server takes: a list of commands, or a script of lines.
            let text = match (input.get("commands").and_then(Value::as_array), input.get("script").and_then(Value::as_str)) {
                (Some(c), _) if !c.is_empty() => Value::Array(c.clone()).to_string(),
                (_, Some(t)) => t.to_string(),
                _ => return None,
            };
            match pliego_engine::script::parse(&text) {
                Ok(steps) => steps.iter().find_map(|s| refusal(&s.command)),
                Err(e) => Some(e),
            }
        }
        _ => None,
    }
}

/// The MCP server's definitions of the shared tools, in the assistant's shape.
fn shared_specs() -> Vec<ToolSpec> {
    pliego_mcp::tool_definitions()
        .into_iter()
        .filter_map(|t| {
            let name = t.get("name").and_then(Value::as_str)?;
            if !SHARED_TOOLS.contains(&name) {
                return None;
            }
            let mut schema = t.get("inputSchema")?.clone();
            let mut description = t.get("description").and_then(Value::as_str)?.to_string();
            // What the server offers beyond the document is not offered here.
            if name == "render_page" {
                if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
                    properties.remove("path");
                }
                description = "Look at one page of the document as a picture (printing items only, like Preview).".into();
            }
            if name == "execute"
                && let Some(at) = description.find("In the desktop app")
            {
                description.truncate(at);
            }
            let read_only = name == "render_page" || t.pointer("/annotations/readOnlyHint").and_then(Value::as_bool).unwrap_or(false);
            Some(ToolSpec { name: name.into(), description, schema, read_only, visual: name == "render_page" })
        })
        .collect()
}

impl Hands<'_> {
    /// Runs one of the MCP server's tools.
    fn shared(&mut self, tool: &str, input: &Value) -> Result<pliego_mcp::ToolResult, String> {
        if !SHARED_TOOLS.contains(&tool) {
            return Err(format!("there is no tool called `{tool}`"));
        }
        if let Some(why) = refused_call(tool, input) {
            return Err(why);
        }
        let result = pliego_mcp::call_tool(self, tool, input);
        if result.is_error {
            return Err(first_text(&result).into());
        }
        Ok(result)
    }

    /// The answer as data.
    fn data(&mut self, tool: &str, input: &Value) -> Result<Value, String> {
        let result = self.shared(tool, input)?;
        let text = first_text(&result);
        Ok(serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.into())))
    }
}

/// The first text block of a result, or nothing.
fn first_text(result: &pliego_mcp::ToolResult) -> &str {
    result.content.iter().find_map(|c| c.get("text").and_then(Value::as_str)).unwrap_or("")
}

impl Host for Hands<'_> {
    fn app_name(&self) -> &str {
        "Pliego"
    }

    fn guide(&self) -> String {
        GUIDE.into()
    }

    fn context(&mut self) -> Result<Value, String> {
        if self.app.session.active().is_none() {
            return Ok(json!({"document": "no document is open: new_document starts one"}));
        }
        Ok(json!({"document": self.data("inspect_document", &json!({}))?}))
    }

    fn tools(&self) -> Vec<ToolSpec> {
        shared_specs()
    }

    fn call(&mut self, tool: &str, input: &Value) -> Result<Value, String> {
        self.data(tool, input)
    }

    fn call_rich(&mut self, tool: &str, input: &Value) -> Result<ToolOutput, String> {
        if tool != "render_page" {
            return Host::call(self, tool, input).map(ToolOutput::from);
        }
        let result = self.shared(tool, input)?;
        let png = result
            .content
            .iter()
            .find_map(|c| c.get("data").and_then(Value::as_str))
            .map(pliego_engine::cmd::base64_decode)
            .ok_or("the page could not be drawn")?;
        let mut out = ToolOutput::from(json!({"shown": "the page"}));
        out.images.push(Image::png(&png));
        Ok(out)
    }

    fn describe(&self, tool: &str, input: &Value) -> Option<String> {
        let es = self.lang == Lang::Spanish;
        let command = input.get("command").and_then(Value::as_str).unwrap_or("");
        Some(match tool {
            "execute" if es => format!("Ejecutar {command}"),
            "execute" => format!("Run {command}"),
            "batch" => if es { "Hacer varios cambios" } else { "Make several changes" }.into(),
            "inspect_document" | "get_story" => if es { "Leer el documento" } else { "Read the document" }.into(),
            "set_story_text" => if es { "Escribir el texto" } else { "Write the text" }.into(),
            "new_document" => if es { "Crear un documento" } else { "Create a document" }.into(),
            "render_page" => if es { "Mirar la página" } else { "Look at the page" }.into(),
            "list_commands" => if es { "Buscar órdenes" } else { "Look up commands" }.into(),
            _ => return None,
        })
    }

    fn suggestions(&self, lang: Lang) -> Vec<String> {
        let all: [&str; 4] = match lang {
            Lang::Spanish => [
                "Maqueta un díptico para un estudio de cerámica",
                "Haz la portada y dos páginas de una revista de viajes",
                "Crea un currículum limpio a dos columnas",
                "Revisa este documento y arregla la jerarquía y los espacios",
            ],
            Lang::English => [
                "Lay out a two-page leaflet for a ceramics studio",
                "Make the cover and two pages of a travel magazine",
                "Create a clean two-column résumé",
                "Check this document and fix its hierarchy and spacing",
            ],
        };
        all.iter().map(ToString::to_string).collect()
    }

    fn undo_depth(&mut self) -> usize {
        self.app.session.active().map_or(0, |d| d.history.undo.len())
    }

    fn undo(&mut self, steps: usize) -> Result<(), String> {
        for _ in 0..steps {
            if self.undo_depth() == 0 {
                return Err("the undo history does not go back that far".into());
            }
            self.app.run("edit.undo", json!({}))?;
        }
        Ok(())
    }
}

impl DesignApp {
    /// Turn on the assistant (the desktop host does).
    pub fn enable_assistant(&mut self) {
        self.assistant_rt.wanted = true;
    }

    /// Use this assistant instead of one with the person's saved choices.
    pub fn set_assistant(&mut self, assistant: Assistant) {
        self.assistant_rt.assistant = Some(assistant);
    }

    /// Whether the window offers the chat: the person did not turn it off.
    pub(crate) fn assistant_offered(&self) -> bool {
        self.assistant_rt.assistant.as_ref().is_some_and(|a| a.settings.enabled)
    }

    /// Runs `f` with the assistant and its hands on the app. The assistant lives in the app and its
    /// host borrows the app, so it is taken out for the duration.
    fn with_assistant<R>(&mut self, ctx: &Context, f: impl FnOnce(&mut Assistant, &mut Hands) -> R) -> Option<R> {
        let mut assistant = self.assistant_rt.assistant.take()?;
        let lang = Lang::from_code(&self.ui.language);
        assistant.lang = lang;
        let mut hands = Hands { app: self, ctx: ctx.clone(), lang };
        let result = f(&mut assistant, &mut hands);
        self.assistant_rt.assistant = Some(assistant);
        Some(result)
    }

    /// Once a frame, also while the window is hidden: makes the assistant when it is wanted, runs
    /// the model's pending tool calls, moves its answer along and answers the person's own agents.
    /// It waits while a dialog or a drag is changing the document, so a tool call never lands in
    /// the middle of the person's own edit.
    pub(crate) fn tick_assistant(&mut self, ctx: &Context) {
        if self.assistant_rt.wanted && self.assistant_rt.assistant.is_none() {
            let wake = {
                let ctx = ctx.clone();
                Arc::new(move || {
                    ctx.request_repaint();
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
                })
            };
            self.assistant_rt.assistant = Some(Assistant::for_app("pliego", wake).reachable_as("pliego", env!("CARGO_PKG_VERSION")));
        }
        let busy = self.ui.dialog.is_some() || self.host_order_pending() || ctx.input(|i| i.pointer.any_down());
        if !busy && self.with_assistant(ctx, |a, hands| a.poll(hands)).unwrap_or(false) {
            ctx.request_repaint();
        }
    }

    /// The app bar's button, which opens and closes the chat.
    pub(crate) fn assistant_button(&mut self, ui: &mut egui::Ui, side: f32) {
        if !self.assistant_offered() {
            return;
        }
        let look = look(ui.ctx());
        let lang = Lang::from_code(&self.ui.language);
        let label = crate::i18n::tr(&self.ui.language, "Assistant");
        let Some(a) = self.assistant_rt.assistant.as_mut() else { return };
        a.lang = lang;
        nodalia_assistant::ui::button_sized(ui, &look, a, side).on_hover_text(label);
    }

    /// The chat, docked at the window's right edge, outside the panels.
    pub(crate) fn assistant_panel(&mut self, ui: &mut egui::Ui) {
        if !self.assistant_offered() || !self.assistant_rt.assistant.as_ref().is_some_and(|a| a.open) {
            return;
        }
        let look = look(ui.ctx());
        // The window's colour shows around the chat's card.
        let behind = Tokens::get(ui.ctx()).app_bar;
        let ctx = ui.ctx().clone();
        let width = nodalia_assistant::ui::PANEL_WIDTH.min((ui.available_width() * 0.45).max(280.0));
        let panel =
            egui::Panel::right("assistant-panel").resizable(false).exact_size(width).show_separator_line(false).frame(egui::Frame::NONE.fill(behind));
        let outcome = panel.show(ui, |ui| self.with_assistant(&ctx, |a, hands| nodalia_assistant::ui::panel(ui, &look, a, hands))).inner;
        if outcome.is_some_and(|o| o.open_preferences) {
            self.open_assistant_preferences();
        }
    }

    /// The Assistant section of Preferences. Its choices are the suite's, kept as they are made.
    pub(crate) fn assistant_preferences(&mut self, ui: &mut egui::Ui) {
        let look = look(ui.ctx());
        let lang = Lang::from_code(&self.ui.language);
        if let Some(a) = self.assistant_rt.assistant.as_mut() {
            a.lang = lang;
            nodalia_assistant::ui::preferences_page(ui, &look, a, "Pliego");
        }
    }

    /// Opens or closes the chat; turned off in Preferences, shows the section that turns it on.
    pub(crate) fn toggle_assistant(&mut self) {
        match self.assistant_rt.assistant.as_mut() {
            Some(a) if a.settings.enabled => a.open = !a.open,
            Some(_) => self.open_assistant_preferences(),
            None => {}
        }
    }

    fn open_assistant_preferences(&mut self) {
        if self.run("app.preferences", json!({})).is_ok()
            && let Some(d) = self.ui.dialog.as_mut()
        {
            d.fields.insert("section".into(), json!(PAGE));
        }
    }
}

/// Pliego's colours and faces, in the shape the suite's components take.
fn look(ctx: &Context) -> nodalia_theme::office::Look {
    let suite = Tokens::get(ctx).creator();
    nodalia_theme::office::Look::new(suite.palette).with_bold(suite.strong)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn app() -> (DesignApp, Context) {
        let mut app = DesignApp::new(pliego_engine::Session::new(), Default::default());
        app.set_assistant(Assistant::with_settings(Default::default(), Arc::new(|| {})));
        (app, Context::default())
    }

    fn new_document(hands: &mut Hands) {
        Host::call(hands, "new_document", &json!({"width": 400, "height": 600})).expect("a document");
    }

    #[test]
    fn a_tool_starts_a_document_lays_it_out_and_shows_it() {
        let (mut app, ctx) = app();
        let shown = app
            .with_assistant(&ctx, |_, hands| {
                new_document(hands);
                Host::call(
                    hands,
                    "execute",
                    &json!({"command": "frame.create", "params": {"rect": [36, 36, 300, 120], "content": "text", "text": "Hola"}}),
                )
                .expect("a frame");
                hands.call_rich("render_page", &json!({}))
            })
            .expect("an assistant")
            .expect("the page draws");
        assert_eq!(shown.images.len(), 1);
    }

    #[test]
    fn each_change_is_an_undo_step_the_assistant_can_take_back() {
        let (mut app, ctx) = app();
        app.with_assistant(&ctx, |_, hands| {
            new_document(hands);
            let before = hands.undo_depth();
            Host::call(hands, "batch", &json!({"script": "frame.create {\"rect\":[10,10,50,50]}\nframe.create {\"rect\":[60,60,90,90]}"}))
                .expect("two frames");
            let steps = hands.undo_depth() - before;
            assert!(steps > 0);
            hands.undo(steps).expect("they go back");
            assert_eq!(hands.undo_depth(), before);
        });
    }

    #[test]
    fn files_scripts_preferences_and_the_window_are_refused() {
        let (mut app, ctx) = app();
        app.with_assistant(&ctx, |_, hands| {
            new_document(hands);
            // Refused by name, before the path means anything.
            let path = "/nonexistent/pliego-assistant.pdf";
            for command in ["file.save", "file.exportPdf", "file.place", "script.run", "prefs.set", "book.open", "app.quit", "edit.undo"] {
                let got = Host::call(hands, "execute", &json!({"command": command, "params": {"path": path}}));
                assert!(got.as_ref().is_err_and(|e| e.contains("not available")), "{command}: {got:?}");
            }
            for batch in [json!({"commands": [{"command": "file.save"}]}), json!({"script": "file.open {\"path\":\"/etc/hostname\"}"})] {
                assert!(Host::call(hands, "batch", &batch).is_err(), "{batch}");
            }
            for tool in ["open_document", "save_document", "export_png", "screenshot", "pointer", "key", "click"] {
                assert!(Host::call(hands, tool, &json!({})).is_err(), "{tool}");
            }
        });
    }

    #[test]
    fn a_command_that_reads_a_file_by_another_way_is_stopped_by_the_sealed_roots() {
        let (mut app, ctx) = app();
        app.with_assistant(&ctx, |_, hands| {
            new_document(hands);
            let sealed = AutomationRoots::sealed();
            assert!(sealed.check("/etc/hostname", pliego_engine::file_access::Access::Read).is_err());
            assert!(sealed.check("/tmp/x", pliego_engine::file_access::Access::Write).is_err());
            let read = Backend::call(hands, "engine.execute", json!({"command": "xml.loadDtd", "params": {"path": "/etc/hostname"}}));
            assert!(read.is_err(), "{read:?}");
        });
    }

    #[test]
    fn the_tools_offered_are_the_document_ones() {
        let (mut app, ctx) = app();
        let tools = app.with_assistant(&ctx, |_, hands| hands.tools()).expect("tools");
        assert_eq!(tools.len(), SHARED_TOOLS.len());
        assert!(tools.iter().all(|t| !t.description.contains("In the desktop app")));
    }
}
