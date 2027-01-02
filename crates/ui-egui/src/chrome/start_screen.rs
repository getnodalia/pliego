use super::{Color32, Content, DesignApp, Sense, Stroke, Tokens, json, semibold, vec2};

pub fn start_screen(app: &mut DesignApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let r = ui.available_rect_before_wrap();
    if t.nodalia {
        creator_home(app, ui, r);
        return;
    }
    ui.painter().rect_filled(r, 0.0, t.panel_darker);
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(r.shrink(48.0)).layout(egui::Layout::top_down(if crate::i18n::is_rtl(&app.ui.language) {
            egui::Align::Max
        } else {
            egui::Align::Min
        })),
        |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.label(crate::rtl::widget(
                    ui,
                    egui::RichText::new(crate::i18n::tr(&app.ui.language, "Welcome to Pliego")).font(semibold(28.0)).color(t.text_strong),
                ));
                ui.label(crate::rtl::widget(
                    ui,
                    egui::RichText::new(crate::i18n::tr(&app.ui.language, "Page layout for print and screen — fast, open and scriptable."))
                        .size(15.0)
                        .color(t.text_dim),
                ));
                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(crate::rtl::widget(
                                ui,
                                egui::RichText::new(crate::i18n::tr(&app.ui.language, "  New file  ")).size(14.0).color(Color32::WHITE),
                            ))
                            .fill(t.accent_strong)
                            .corner_radius(16.0)
                            .min_size(vec2(0.0, 32.0)),
                        )
                        .clicked()
                    {
                        let _ = app.run("app.newDocumentDialog", json!({}));
                    }
                    if ui
                        .add(
                            egui::Button::new(crate::rtl::widget(ui, egui::RichText::new(crate::i18n::tr(&app.ui.language, "  Open  ")).size(14.0)))
                                .corner_radius(16.0)
                                .min_size(vec2(0.0, 32.0)),
                        )
                        .clicked()
                    {
                        let _ = app.run("app.openDialog", json!({}));
                    }
                    if ui
                        .add(
                            egui::Button::new(crate::rtl::widget(
                                ui,
                                egui::RichText::new(crate::i18n::tr(&app.ui.language, "  Open sample magazine  ")).size(14.0),
                            ))
                            .corner_radius(16.0)
                            .min_size(vec2(0.0, 32.0)),
                        )
                        .clicked()
                    {
                        let _ = app.run("file.newSample", json!({}));
                    }
                });
                recent_files(app, ui);
                ui.add_space(24.0);
                ui.label(crate::rtl::widget(
                    ui,
                    egui::RichText::new(crate::i18n::tr(&app.ui.language, "Start a new document")).font(semibold(15.0)).color(t.text_strong),
                ));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for p in pliego_doc::build::PRESETS.iter().filter(|p| p.intent == pliego_doc::Intent::Print) {
                        let (cr, resp) = ui.allocate_exact_size(vec2(120.0, 150.0), Sense::click());
                        let hov = resp.hovered();
                        ui.painter().rect_filled(cr, 6.0, if hov { t.hover } else { t.panel });
                        let k = (80.0 / p.width.max(p.height)) as f32;
                        let pr = egui::Rect::from_center_size(cr.center() - vec2(0.0, 14.0), vec2(p.width as f32 * k, p.height as f32 * k));
                        ui.painter().rect_filled(pr, 0.0, Color32::from_gray(245));
                        ui.painter().text(
                            egui::pos2(cr.center().x, cr.max.y - 26.0),
                            egui::Align2::CENTER_CENTER,
                            crate::i18n::tr(&app.ui.language, p.name),
                            semibold(12.0),
                            t.text_strong,
                        );
                        ui.painter().text(
                            egui::pos2(cr.center().x, cr.max.y - 11.0),
                            egui::Align2::CENTER_CENTER,
                            format!("{} × {}", pliego_geom::format_measure(p.width, p.units), pliego_geom::format_measure(p.height, p.units)),
                            egui::FontId::proportional(10.0),
                            t.text_dim,
                        );
                        if resp.clicked() {
                            let _ = app.run("file.new", json!({"preset": p.name}));
                        }
                    }
                });
            });
        },
    );
    let _ = Content::Unassigned;
}

/// Recent files shown on the start screen (File › Open Recent has them all).
const START_SCREEN_RECENT: usize = 8;

/// Start screen: the most recent files as cards with the first page's picture (saved in the file)
/// and the name; the full path is the tooltip. A file that is gone is dimmed and says so when
/// clicked. Nothing when the list is empty.
fn recent_files(app: &mut DesignApp, ui: &mut egui::Ui) {
    if app.session.prefs.recent_files.is_empty() {
        return;
    }
    let t = Tokens::get(ui.ctx());
    ui.add_space(24.0);
    ui.label(crate::rtl::widget(
        ui,
        egui::RichText::new(crate::i18n::tr(&app.ui.language, "Recent files")).font(semibold(15.0)).color(t.text_strong),
    ));
    ui.add_space(8.0);
    let rows: Vec<(usize, String)> = app.session.prefs.recent_files.iter().take(START_SCREEN_RECENT).cloned().enumerate().collect();
    let mut open = None;
    ui.horizontal_wrapped(|ui| {
        for (i, path) in rows {
            let stat = recent_file_stat(ui.ctx(), &path);
            let there = stat.exists;
            let modified = there.then_some(stat.modified);
            let (cr, resp) = ui.allocate_exact_size(vec2(140.0, 170.0), Sense::click());
            let resp = resp.on_hover_text(&path);
            ui.painter().rect_filled(cr, 6.0, if resp.hovered() { t.hover } else { t.panel });
            let area = egui::Rect::from_min_size(cr.min + vec2(20.0, 12.0), vec2(100.0, 108.0));
            match modified.and_then(|m| recent_preview_texture(ui.ctx(), &path, m)) {
                Some(tex) => {
                    let size = tex.size_vec2();
                    let k = (area.width() / size.x).min(area.height() / size.y);
                    let pr = egui::Rect::from_center_size(area.center(), size * k);
                    ui.painter().image(tex.id(), pr, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    ui.painter().rect_stroke(pr, 0.0, Stroke::new(1.0, t.border), egui::StrokeKind::Outside);
                }
                // No picture (saved before files had one) or the file is gone: a blank page.
                None => {
                    let pr = egui::Rect::from_center_size(area.center(), vec2(62.0, 80.0));
                    ui.painter().rect_filled(pr, 0.0, if there { Color32::from_gray(245) } else { Color32::from_gray(110) });
                }
            }
            let color = if there { t.text_strong } else { t.text_dim };
            // The name without `.pli`, on up to two lines (broken after a space or dash).
            let label = crate::menus::recent_label(&path);
            let name = label.strip_suffix(".pli").or_else(|| label.strip_suffix(".pliego")).unwrap_or(&label).to_string();
            let mut job = egui::text::LayoutJob::simple(name, semibold(12.0), color, cr.width() - 12.0);
            job.wrap.max_rows = 2;
            job.halign = egui::Align::Center;
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(egui::pos2(cr.center().x, area.max.y + 8.0), galley, color);
            if resp.clicked() {
                open = Some(i);
            }
        }
    });
    if let Some(i) = open {
        let _ = app.run("app.openRecent", json!({"index": i}));
    }
}

/// How often a recent file is looked up on disk again, in ms: the start screen and the Open Recent
/// menu draw every frame and must not touch the file system each time.
pub(super) const RECENT_STAT_MS: f64 = 3000.0;

/// A recent file as last seen on disk.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecentStat {
    pub exists: bool,
    pub modified: Option<std::time::SystemTime>,
    checked: f64,
}

/// Whether recent file `path` is there and when it last changed, looked up again at most every
/// [`RECENT_STAT_MS`].
pub(crate) fn recent_file_stat(ctx: &egui::Context, path: &str) -> RecentStat {
    recent_file_stat_at(ctx, path, crate::now_ms())
}

pub(super) fn recent_file_stat_at(ctx: &egui::Context, path: &str, now: f64) -> RecentStat {
    let key = egui::Id::unique(("recent_stat", path));
    if let Some(st) = ctx.data(|d| d.get_temp::<RecentStat>(key))
        && (0.0..RECENT_STAT_MS).contains(&(now - st.checked))
    {
        return st;
    }
    let meta = pliego_engine::io::metadata(path).ok().filter(pliego_engine::io::Metadata::is_file);
    let st = RecentStat { exists: meta.is_some(), modified: meta.and_then(|m| m.modified().ok()), checked: now };
    ctx.data_mut(|d| d.insert_temp(key, st.clone()));
    st
}

/// A recent file's picture: being made, or made (`None`: the file has none).
#[derive(Clone)]
enum Thumb {
    Pending(std::sync::Arc<std::sync::Mutex<Option<Option<pliego_engine::cmd::RecentPreview>>>>),
    Ready(Option<egui::TextureHandle>),
}

/// The texture of a recent file's first-page picture, made once per file version. It is read, or
/// drawn, away from the UI thread, one file at a time.
fn recent_preview_texture(ctx: &egui::Context, path: &str, modified: Option<std::time::SystemTime>) -> Option<egui::TextureHandle> {
    type Cached = (Option<std::time::SystemTime>, Thumb);
    let key = egui::Id::unique(("recent_preview", path));
    let cached = ctx.data(|d| d.get_temp::<Cached>(key)).filter(|(m, _)| *m == modified).map(|(_, t)| t);
    let slot = match cached {
        Some(Thumb::Ready(tex)) => return tex,
        Some(Thumb::Pending(slot)) => slot,
        None => {
            let slot = std::sync::Arc::default();
            start_preview(ctx, path, &slot);
            ctx.data_mut(|d| d.insert_temp::<Cached>(key, (modified, Thumb::Pending(std::sync::Arc::clone(&slot)))));
            slot
        }
    };
    let done = slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()?;
    let tex = done.and_then(|p| {
        let size = [usize::try_from(p.width).ok()?, usize::try_from(p.height).ok()?];
        (size[0].checked_mul(size[1])?.checked_mul(4)? == p.rgba.len()).then(|| {
            ctx.load_texture(format!("recent_preview:{path}"), egui::ColorImage::from_rgba_unmultiplied(size, &p.rgba), egui::TextureOptions::LINEAR)
        })
    });
    ctx.data_mut(|d| d.insert_temp::<Cached>(key, (modified, Thumb::Ready(tex.clone()))));
    tex
}

/// Make `path`'s picture into `slot` and ask for a repaint.
fn start_preview(ctx: &egui::Context, path: &str, slot: &std::sync::Arc<std::sync::Mutex<Option<Option<pliego_engine::cmd::RecentPreview>>>>) {
    let (ctx, path, slot) = (ctx.clone(), path.to_string(), std::sync::Arc::clone(slot));
    let work = move || {
        let preview = pliego_engine::cmd::recent_preview(&path);
        *slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(preview);
        ctx.request_repaint();
    };
    // The web build has no files to read here, and no threads.
    #[cfg(target_arch = "wasm32")]
    work();
    #[cfg(not(target_arch = "wasm32"))]
    {
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        // If no thread can be started the card keeps its blank page.
        let _ = std::thread::Builder::new().name("recent-preview".into()).spawn(move || {
            let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            work();
        });
    }
}

/// The sheets the Creator Home shows first.
const FIRST_SHEETS: [&str; 6] = ["A4", "Letter", "A3", "A5", "Tabloid", "Business Card"];

/// The Creator Home (`nodalia_theme::creator_start`): the presets as blank sheets, and the recent
/// files on a tray under them.
fn creator_home(app: &mut DesignApp, ui: &mut egui::Ui, rect: egui::Rect) {
    use nodalia_theme::creator_start as start;
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language.clone();
    let tr = |s: &'static str| crate::i18n::tr(&lang, s);

    // All that Preferences keeps: the tray scrolls, and "See all" shows the whole list.
    let paths: Vec<String> = app.session.prefs.recent_files.clone();
    let recent: Vec<_> = paths
        .iter()
        .map(|path| {
            let label = crate::menus::recent_label(path);
            let name = label.strip_suffix(".pli").or_else(|| label.strip_suffix(".pliego")).unwrap_or(&label).to_string();
            let stat = recent_file_stat(ui.ctx(), path);
            let thumb = stat.exists.then_some(stat.modified).and_then(|m| recent_preview_texture(ui.ctx(), path, m)).map(|t| (t.id(), t.size_vec2()));
            (name, thumb)
        })
        .collect();
    let remove = [tr("Remove from Recent"), tr("Clear Recent Files")];
    let works: Vec<start::Work> = paths
        .iter()
        .zip(&recent)
        .map(|(path, (name, thumb))| start::Work { title: name, path, thumb: *thumb, menu: &remove, ..start::Work::default() })
        .collect();

    // Every print preset, so that none needs New Document (#248); the usual ones first, as the row
    // of sheets scrolls.
    let mut presets: Vec<_> = pliego_doc::build::PRESETS.iter().filter(|p| p.intent == pliego_doc::Intent::Print).collect();
    presets.sort_by_key(|p| FIRST_SHEETS.iter().position(|name| *name == p.name).unwrap_or(FIRST_SHEETS.len()));
    let details: Vec<String> = presets
        .iter()
        .map(|p| format!("{} × {}", pliego_geom::format_measure(p.width, p.units), pliego_geom::format_measure(p.height, p.units)))
        .collect();
    let sheets: Vec<start::Sheet> = presets
        .iter()
        .zip(&details)
        .map(|(p, detail)| start::Sheet { name: tr(p.name), detail, size: (p.width.round() as u32, p.height.round() as u32) })
        .collect();

    let shelves = [start::Shelf { title: "", works: &works, empty: tr("Drop a Pliego, IDML or PDF file anywhere to open it.") }];
    let extras = [tr("Sample Magazine"), tr("Website")];
    let page =
        start::Home { words: start::words(&lang), kind: start::Kind::Publication, sheets: &sheets, custom: true, shelves: &shelves, extras: &extras };
    let mut state = std::mem::take(&mut app.home_start);
    let picked = start::view(ui, &home_style(&t), nodalia_theme::Accent::Pliego, rect, &page, &mut state);
    app.home_start = state;

    match picked {
        Some(start::Pick::Sheet(i)) => {
            if let Some(p) = presets.get(i) {
                let _ = app.run("file.new", json!({"preset": p.name}));
            }
        }
        Some(start::Pick::Custom) => {
            let _ = app.run("app.newDocumentDialog", json!({}));
        }
        Some(start::Pick::Open) => {
            let _ = app.run("app.openDialog", json!({}));
        }
        Some(start::Pick::Extra(0)) => {
            let _ = app.run("file.newSample", json!({}));
        }
        Some(start::Pick::Extra(_)) => {
            let _ = app.run("help.website", json!({}));
        }
        Some(start::Pick::Work { index, .. }) => {
            let _ = app.run("app.openRecent", json!({"index": index}));
        }
        Some(start::Pick::Menu { index, item, .. }) => {
            if item != 0 {
                app.session.prefs.recent_files.clear();
            } else if index < app.session.prefs.recent_files.len() {
                app.session.prefs.recent_files.remove(index);
            }
        }
        None => {}
    }
}

/// The Home's colours and fonts: it fills the canvas island, in its colour.
fn home_style(t: &Tokens) -> nodalia_theme::shell::Style {
    let mut colors = nodalia_theme::shell::Colors::new(t.dark, nodalia_theme::Accent::Pliego);
    colors.bg = nodalia_theme::Rgba::new(t.app_bar.r(), t.app_bar.g(), t.app_bar.b(), 255);
    let semibold = egui::FontFamily::Name("semibold".into());
    nodalia_theme::shell::Style::new(colors).strong_family(semibold.clone()).medium_family(semibold)
}

/// Pliego's mark: the app icon, or, should it not decode, a folded sheet (a *pliego*) on Pliego's
/// accent drawn in code.
pub(crate) fn paint_mark(p: &egui::Painter, r: egui::Rect, t: &Tokens) {
    let s = r.width().min(r.height());
    let r = egui::Rect::from_center_size(r.center(), vec2(s, s));
    if let Some(tex) = crate::brand::mark(p.ctx(), s) {
        p.image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        return;
    }
    p.rect_filled(r, s * 0.24, t.accent);
    let at = |x: f32, y: f32| egui::pos2(r.min.x + x * s, r.min.y + y * s);
    let paper = Color32::WHITE;
    // The left leaf, then the right one folded towards it.
    p.add(egui::Shape::convex_polygon(vec![at(0.22, 0.26), at(0.49, 0.32), at(0.49, 0.80), at(0.22, 0.74)], paper, Stroke::NONE));
    p.add(egui::Shape::convex_polygon(
        vec![at(0.53, 0.32), at(0.78, 0.22), at(0.78, 0.70), at(0.53, 0.80)],
        paper.gamma_multiply(0.82),
        Stroke::NONE,
    ));
}
