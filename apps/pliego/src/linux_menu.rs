//! The Linux desktop's global menu: Pliego's menus handed to the shared `nodalia-global-menu`
//! exporter, which puts them in the desktop's top bar (Nodalia's). The menus are the in-window
//! bar's (`menus::menu_tree`); this file only maps them and hands the chosen commands back.
//!
//! A window on Wayland has no global id, so only a registrar that pairs a menu with its window by
//! process can show it: Nodalix's. With any other registrar, none, or one that goes away, the
//! menus stay in (or come back to) the window. Keys stay with the window: the shortcuts run as
//! they do without a global menu.

use std::collections::HashMap;

use nodalia_global_menu::{Action, Entry, GlobalMenu as Exporter, Menu};
use pliego_ui_egui::DesignApp;
use pliego_ui_egui::menus::{self, Item};
use serde_json::Value as Json;

/// How often the menus' labels, enablement and checks are read again.
const REFRESH_MS: f64 = 250.0;

/// A command's label, enablement and check; `None` leaves the command out.
type ItemFn<'a> = &'a dyn Fn(&str, &str, &Json) -> Option<(String, bool, Option<bool>)>;

/// What a command is called to the exporter: its id and params, so it stays the same while the
/// bar changes around it.
fn id_of(command: &str, params: &Json) -> String {
    format!("{command}\u{1f}{params}")
}

/// `entries` as the exporter's items; the commands they run are collected by id into `commands`.
fn items_of(entries: &[Item], commands: &mut HashMap<String, (String, Json)>, item: ItemFn<'_>, title: &dyn Fn(&str) -> String) -> Vec<Entry> {
    let mut out = Vec::new();
    for e in entries {
        match e {
            Item::Sep => out.push(Entry::Separator),
            Item::Sub(label, children) => out.push(Entry::Submenu(Menu::new(title(label), items_of(children, commands, item, title)))),
            Item::Cmd { label, id, params, .. } => {
                let Some((label, enabled, checked)) = item(label, id, params) else { continue };
                let key = id_of(id, params);
                commands.entry(key.clone()).or_insert_with(|| (id.clone(), params.clone()));
                let mut action = Action::new(key, label).enabled(enabled);
                if let Some(on) = checked {
                    action = action.checked(on);
                }
                out.push(Entry::Action(action));
            }
        }
    }
    out
}

/// `tree` as the exporter's menus (which drops stray separators and empty menus), and its
/// commands by id.
fn menus_of(tree: &[(String, Vec<Item>)], item: ItemFn<'_>, title: &dyn Fn(&str) -> String) -> (Vec<Menu>, HashMap<String, (String, Json)>) {
    let mut commands = HashMap::new();
    let menus = tree.iter().map(|(name, entries)| Menu::new(title(name), items_of(entries, &mut commands, item, title))).collect();
    (menus, commands)
}

/// The in-window menus as `app` shows them now, with File › Open Recent filled in.
fn tree_of(app: &DesignApp) -> Vec<(String, Vec<Item>)> {
    fn fill_recent(entries: &mut [Item], path: &str, app: &DesignApp) {
        for e in entries {
            if let Item::Sub(label, children) = e {
                let path = format!("{path}/{label}");
                if path == menus::OPEN_RECENT {
                    let mut recent = menus::recent_items(app);
                    recent.append(children);
                    *children = recent;
                } else {
                    fill_recent(children, &path, app);
                }
            }
        }
    }
    let mut tree: Vec<(String, Vec<Item>)> = menus::menu_tree().into_iter().map(|(t, e)| (t.to_string(), e)).collect();
    for (title, entries) in &mut tree {
        fill_recent(entries, title, app);
    }
    tree
}

/// The menus for `app` now: translated labels, enablement and checks.
fn current_menus(app: &DesignApp, ctx: &egui::Context) -> (Vec<Menu>, HashMap<String, (String, Json)>) {
    let lang = app.ui.language.clone();
    let title = |label: &str| menus::native_label(pliego_ui_egui::i18n::tr(&lang, label));
    let item = |label: &str, id: &str, params: &Json| {
        if !menus::shown(app, id) {
            return None;
        }
        let label = if id == "app.openRecent" { label.to_string() } else { title(label) };
        Some((label, menus::native_menu_enabled(app, ctx, id), menus::checked(app, id, params)))
    };
    menus_of(&tree_of(app), &item, &title)
}

/// The exported menus, kept in step with the app from its frames.
pub struct GlobalMenu {
    exporter: Exporter,
    commands: HashMap<String, (String, Json)>,
    last_refresh: f64,
}

impl GlobalMenu {
    /// Runs the commands chosen in the top bar, tells the window whether to draw its own menus,
    /// and every [`REFRESH_MS`] sends the desktop the menus as they are now.
    pub fn poll(&mut self, app: &mut DesignApp, ctx: &egui::Context) {
        let mut chosen = self.exporter.take().into_iter().filter_map(|id| self.commands.get(&id).cloned());
        app.poll_native_actions(ctx, || chosen.next());
        let accepted = self.exporter.shown();
        app.global_menu = accepted;
        let now = pliego_ui_egui::now_ms();
        if !accepted || now - self.last_refresh < REFRESH_MS {
            return;
        }
        self.last_refresh = now;
        let (menus, commands) = current_menus(app, ctx);
        self.commands = commands;
        // The shell hears of it only when something changed.
        self.exporter.update(&menus);
    }
}

/// Whether Pliego's window is a Wayland one: winit picks Wayland when the session has it, unless
/// told otherwise.
pub fn on_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var("WINIT_UNIX_BACKEND").map_or(true, |b| b != "x11")
}

/// Export the menus and register them with the desktop's registrar, now and whenever a registrar
/// appears. `None` (the menus stay in the window) off Wayland, without a session bus, or with
/// `PLIEGO_NO_NATIVE_MENU` set.
pub fn install(app: &DesignApp, ctx: &egui::Context) -> Option<GlobalMenu> {
    if !on_wayland() || std::env::var_os("PLIEGO_NO_NATIVE_MENU").is_some() {
        return None;
    }
    let (menus, commands) = current_menus(app, ctx);
    let wake = app.native_action_notifier(ctx.clone());
    let Some(exporter) = Exporter::start(&menus, move || wake()) else {
        log::info!("global menu: no session bus; the menus stay in the window");
        return None;
    };
    log::info!("global menu: exported; the desktop shows it when its registrar takes it");
    Some(GlobalMenu { exporter, commands, last_refresh: 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cmd(label: &str, id: &str) -> Item {
        Item::Cmd { label: label.into(), id: id.into(), params: Json::Null, shortcut: None }
    }

    fn tree() -> Vec<(String, Vec<Item>)> {
        vec![(
            "File".into(),
            vec![
                cmd("New_Doc", "file.new"),
                Item::Sep,
                Item::Sub("Recent".into(), vec![cmd("a", "file.open"), cmd("Soon", "file.soon")]),
                cmd("Hidden", "cjk.only"),
            ],
        )]
    }

    #[test]
    fn menus_keep_their_structure_enablement_checks_and_hide_what_is_not_shown() {
        let item =
            |label: &str, id: &str, _: &Json| (id != "cjk.only").then(|| (label.to_string(), id != "file.soon", (id == "file.new").then_some(true)));
        let (menus, commands) = menus_of(&tree(), &item, &|l| l.to_string());
        assert_eq!(menus.len(), 1);
        let file = &menus[0].entries;
        assert_eq!(file.len(), 3, "item, separator, submenu: the hidden command is left out");
        assert!(matches!(file.first(), Some(Entry::Action(a)) if a.label == "New_Doc" && a.enabled && a.checked == Some(true)));
        assert!(matches!(file.get(1), Some(Entry::Separator)));
        let Some(Entry::Submenu(recent)) = file.get(2) else { panic!("Recent is a submenu") };
        assert!(matches!(recent.entries.get(1), Some(Entry::Action(a)) if !a.enabled));
        assert_eq!(commands.len(), 3);
    }

    #[test]
    fn a_chosen_id_maps_back_to_its_command_and_params() {
        let (menus, commands) = menus_of(&tree(), &|l, _, _| Some((l.to_string(), true, None)), &|l| l.to_string());
        let id = match menus[0].entries.first() {
            Some(Entry::Action(a)) => a.id.clone(),
            _ => String::new(),
        };
        assert_eq!(commands.get(&id), Some(&("file.new".to_string(), Json::Null)));
    }

    #[test]
    fn the_app_menus_export_with_open_recent_filled_in() {
        let mut app = DesignApp::new(pliego_engine::Session::new(), pliego_ui_egui::Services::default());
        app.session.prefs.note_recent_file("/tmp/brochure.pliego");
        let tree = tree_of(&app);
        assert!(tree.iter().any(|(t, _)| t == "File") && tree.iter().any(|(t, _)| t == "Help"));
        let ctx = egui::Context::default();
        let (menus, commands) = current_menus(&app, &ctx);
        assert_eq!(menus.len(), tree.len());
        assert!(
            commands.values().any(|(command, params)| command == "app.openRecent" && *params == json!({"index": 0})),
            "File › Open Recent lists the recent file"
        );
    }
}
