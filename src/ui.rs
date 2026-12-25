//! The egui front end for RiceBale: four genuinely distinct skins.
//!
//! * Windows 10: flat top toolbar, breadcrumb bar, clean table, bottom status bar.
//! * Luna: XP beige menu bar, 3D bevel toolbar, sunken white table, sunken status bar.
//! * Meridian (Mac): unified rounded toolbar, left archive summary sidebar, clean list.
//! * Phantom: noir-comic style (own frame, slanted toolbar, table on a paper card).
use crate::{
    archive::{self, ArchiveEntry, ArchiveFormat},
    config::{self, Appearance, Language, MAX_RECENT, Settings, Theme},
    i18n::{Lang, shortcut_label, tr},
    phantom::{self, Tone},
    skin::{self, Palette, rgb},
    system_scheme,
};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Key, Margin, Modifiers, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Vec2, WidgetInfo, WidgetType,
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Icon {
    Open,
    Extract,
    NewArchive,
    Up,
    More,
    Folder,
    File,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ViewRow {
    Dir { full_path: String, name: String },
    File { entry: ArchiveEntry, name: String },
}

enum Dialog {
    Open(DirBrowser),
    Extract {
        dir: DirBrowser,
        only: Option<HashSet<String>>,
    },
    Create {
        source: String,
        output: String,
        format: ArchiveFormat,
    },
    About,
    Shortcuts,
    Message {
        title: &'static str,
        text: String,
    },
}

struct DirBrowser {
    dir: PathBuf,
    dir_text: String,
    entries: Vec<(String, bool)>,
    error: Option<String>,
    pick_dirs: bool,
}

impl DirBrowser {
    fn new(dir: PathBuf, pick_dirs: bool) -> Self {
        let mut b = Self {
            dir_text: String::new(),
            dir,
            entries: Vec::new(),
            error: None,
            pick_dirs,
        };
        b.refresh();
        b
    }

    fn refresh(&mut self) {
        self.dir_text = self.dir.display().to_string();
        let res = fs::read_dir(&self.dir).map(|rd| {
            let mut list: Vec<(String, bool)> = rd
                .filter_map(Result::ok)
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') {
                        return None;
                    }
                    let path = e.path();
                    let is_dir = path.is_dir();
                    if self.pick_dirs {
                        is_dir.then_some((name, true))
                    } else {
                        (is_dir || ArchiveFormat::from_path(&path).is_some())
                            .then_some((name, is_dir))
                    }
                })
                .collect();
            list.sort_by(|a, b| {
                b.1.cmp(&a.1)
                    .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
            });
            list
        });
        match res {
            Ok(list) => {
                self.entries = list;
                self.error = None;
            }
            Err(e) => {
                self.entries.clear();
                self.error = Some(e.to_string());
            }
        }
    }

    fn enter(&mut self, next: PathBuf) {
        self.dir = next;
        self.refresh();
    }
}

pub struct RicebaleApp {
    pub settings: Settings,
    pub lang: Lang,
    pub skin: Theme,
    pub dark: bool,
    system_dark: Option<bool>,
    initial_scheme_rx: Option<mpsc::Receiver<Option<bool>>>,
    _scheme_watcher: system_scheme::Watcher,
    active_theme: Option<crate::active_theme::ActiveTheme>,
    theme_watcher: Option<crate::active_theme::Watcher>,

    archive_path: Option<PathBuf>,
    archive_format: Option<ArchiveFormat>,
    archive_file_size: u64,
    entries: Vec<ArchiveEntry>,
    current_dir: String,
    selected: HashSet<String>,
    filter: String,

    dialog: Option<Dialog>,
    toast: Option<(String, Instant)>,
    icon_tex: Option<egui::TextureHandle>,
    bench_started: Option<Instant>,
    last_title: String,
    was_focused: bool,
}

pub fn app_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/ricebale-128.png")).ok()
}

impl RicebaleApp {
    pub fn new(ctx: &egui::Context, settings: Settings, file: Option<PathBuf>) -> Self {
        let lang = Lang::resolve(settings.language);
        let skin = settings.theme.resolve(config::detect_rice());
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        skin::load_fonts_async(ctx.clone(), skin);
        let system_dark = config::env_prefers_dark(|k| std::env::var(k).ok());
        let (scheme_tx, initial_scheme_rx) = mpsc::channel();
        let scheme_ctx = ctx.clone();
        std::thread::spawn(move || {
            let detected = system_scheme::current();
            let _ = scheme_tx.send(detected);
            scheme_ctx.request_repaint();
        });
        let dark = Self::compute_dark(skin, settings.appearance, system_dark, ctx);
        skin::apply_visuals(ctx, skin, dark);
        let mut app = Self {
            settings,
            lang,
            skin,
            dark,
            system_dark,
            initial_scheme_rx: Some(initial_scheme_rx),
            _scheme_watcher: system_scheme::Watcher::start(ctx.clone()),
            active_theme: crate::active_theme::load(),
            theme_watcher: crate::active_theme::Watcher::start(ctx.clone()),
            archive_path: None,
            archive_format: None,
            archive_file_size: 0,
            entries: Vec::new(),
            current_dir: String::new(),
            selected: HashSet::new(),
            filter: String::new(),
            dialog: None,
            toast: None,
            icon_tex: None,
            bench_started: None,
            last_title: String::new(),
            was_focused: true,
        };
        if let Some(path) = file {
            app.open_archive(path);
        }
        app
    }

    pub fn enable_first_frame_bench(&mut self, started_at: Instant) {
        self.bench_started = Some(started_at);
    }

    fn compute_dark(
        skin: Theme,
        appearance: Appearance,
        system_dark: Option<bool>,
        ctx: &egui::Context,
    ) -> bool {
        if !skin::supports_dark(skin) {
            return false;
        }
        config::resolve_dark(appearance, system_dark, || {
            ctx.system_theme().is_some_and(|t| t == egui::Theme::Dark)
        })
    }

    /// Dialog title: uppercase in the Phantom skin only.
    fn head(&self, key: &'static str) -> String {
        let text = self.t(key);
        if self.skin == Theme::Phantom {
            text.to_uppercase()
        } else {
            text.to_owned()
        }
    }

    /// Re-detect the active rice (cheap) for the `system` skin; only a real change re-applies.
    fn refresh_rice(&mut self, ctx: &egui::Context) {
        if self.settings.theme != Theme::System {
            return;
        }
        let next = self.settings.theme.resolve(config::detect_rice());
        if next != self.skin {
            self.skin = next;
            self.apply_theme_and_dark(ctx);
            ctx.request_repaint();
        }
    }

    fn t(&self, key: &'static str) -> &'static str {
        tr(self.lang, key)
    }

    fn sc(&self, shortcut: &str) -> String {
        shortcut_label(shortcut, self.lang == Lang::De)
    }

    fn save_settings(&self) {
        let _ = self.settings.save();
    }

    fn show_toast(&mut self, msg: String) {
        self.toast = Some((msg, Instant::now() + Duration::from_secs(3)));
    }

    fn open_archive(&mut self, path: PathBuf) {
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        match archive::list_archive(&path) {
            Ok((fmt, entries)) => {
                let s = path.display().to_string();
                self.settings.recent.retain(|r| r != &s);
                self.settings.recent.insert(0, s);
                self.settings.recent.truncate(MAX_RECENT);
                self.save_settings();

                self.archive_path = Some(path);
                self.archive_format = Some(fmt);
                self.archive_file_size = size;
                self.entries = entries;
                self.current_dir.clear();
                self.selected.clear();
                self.filter.clear();
            }
            Err(err) => {
                self.dialog = Some(Dialog::Message {
                    title: "Could not open archive",
                    text: format!("{}\n{err}", path.display()),
                });
            }
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match &self.archive_path {
            Some(p) => format!(
                "{} — RiceBale",
                p.file_name().and_then(|n| n.to_str()).unwrap_or("RiceBale")
            ),
            None => "RiceBale".to_owned(),
        };
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    fn apply_theme_and_dark(&mut self, ctx: &egui::Context) {
        self.dark = Self::compute_dark(self.skin, self.settings.appearance, self.system_dark, ctx);
        skin::load_fonts_async(ctx.clone(), self.skin);
        let custom = (self.settings.theme == Theme::System)
            .then_some(self.active_theme.as_ref())
            .flatten();
        skin::apply_visuals_with_palette(
            ctx,
            self.skin,
            skin::palette_with_override(self.skin, self.dark, custom),
        );
    }

    fn poll_system_scheme(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.initial_scheme_rx {
            match rx.try_recv() {
                Ok(detected) => {
                    self.initial_scheme_rx = None;
                    if let Some(dark) = detected {
                        self.system_dark = Some(dark);
                        let next = Self::compute_dark(
                            self.skin,
                            self.settings.appearance,
                            self.system_dark,
                            ctx,
                        );
                        if next != self.dark {
                            self.dark = next;
                            skin::apply_visuals(ctx, self.skin, self.dark);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.initial_scheme_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        if focused && !self.was_focused {
            self.refresh_rice(ctx);
        }
        self.was_focused = focused;
        if self.theme_watcher.as_ref().is_some_and(|w| w.take_changed()) {
            self.active_theme = crate::active_theme::load();
            self.refresh_rice(ctx);
            self.apply_theme_and_dark(ctx);
        }
        if let Some(dark) = self._scheme_watcher.take_change() {
            self.refresh_rice(ctx);
            self.system_dark = Some(dark);
            let next =
                Self::compute_dark(self.skin, self.settings.appearance, self.system_dark, ctx);
            if next != self.dark {
                self.dark = next;
                skin::apply_visuals(ctx, self.skin, self.dark);
            }
        }
    }

    fn default_dir(&self) -> PathBuf {
        self.archive_path
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn total_uncompressed(&self) -> u64 {
        self.entries
            .iter()
            .filter(|e| !e.is_dir)
            .map(|e| e.size)
            .sum()
    }

    fn file_count(&self) -> usize {
        self.entries.iter().filter(|e| !e.is_dir).count()
    }

    fn visible_rows(&self) -> Vec<ViewRow> {
        let query = self.filter.trim().to_ascii_lowercase();
        let mut dirs_seen = HashSet::new();
        let mut dirs = Vec::new();
        let mut files = Vec::new();

        if !query.is_empty() {
            for e in &self.entries {
                if !e.is_dir && e.path.to_ascii_lowercase().contains(&query) {
                    let name = e.path.rsplit('/').next().unwrap_or(&e.path).to_owned();
                    files.push(ViewRow::File {
                        entry: e.clone(),
                        name,
                    });
                }
            }
            return files;
        }

        let prefix = if self.current_dir.is_empty() {
            String::new()
        } else {
            format!("{}/", self.current_dir)
        };
        for e in &self.entries {
            if !e.path.starts_with(&prefix) {
                continue;
            }
            let rest = &e.path[prefix.len()..];
            if rest.is_empty() {
                continue;
            }
            if let Some((dir_name, _)) = rest.split_once('/') {
                if dirs_seen.insert(dir_name.to_owned()) {
                    let full_path = if prefix.is_empty() {
                        dir_name.to_owned()
                    } else {
                        format!("{prefix}{dir_name}")
                    };
                    dirs.push(ViewRow::Dir {
                        full_path,
                        name: dir_name.to_owned(),
                    });
                }
            } else if e.is_dir {
                if dirs_seen.insert(rest.to_owned()) {
                    dirs.push(ViewRow::Dir {
                        full_path: e.path.clone(),
                        name: rest.to_owned(),
                    });
                }
            } else {
                files.push(ViewRow::File {
                    entry: e.clone(),
                    name: rest.to_owned(),
                });
            }
        }
        dirs.sort_by(|a, b| {
            let (ViewRow::Dir { name: na, .. }, ViewRow::Dir { name: nb, .. }) = (a, b) else {
                return std::cmp::Ordering::Equal;
            };
            na.to_lowercase().cmp(&nb.to_lowercase())
        });
        files.sort_by(|a, b| {
            let (ViewRow::File { name: na, .. }, ViewRow::File { name: nb, .. }) = (a, b) else {
                return std::cmp::Ordering::Equal;
            };
            na.to_lowercase().cmp(&nb.to_lowercase())
        });
        dirs.extend(files);
        dirs
    }

    fn go_up(&mut self) {
        if let Some((parent, _)) = self.current_dir.rsplit_once('/') {
            self.current_dir = parent.to_owned();
        } else {
            self.current_dir.clear();
        }
    }

    /// A click selects the row, a double click enters a folder.
    fn row_clicked(&mut self, resp: &egui::Response, key: String, is_dir: bool) {
        if resp.double_clicked() && is_dir {
            self.current_dir = key;
            self.selected.clear();
        } else if resp.clicked() {
            self.selected.clear();
            self.selected.insert(key);
        }
    }

    fn open_open_dialog(&mut self) {
        self.dialog = Some(Dialog::Open(DirBrowser::new(self.default_dir(), false)));
    }

    fn open_extract_dialog(&mut self, only: Option<HashSet<String>>) {
        let dir = DirBrowser::new(self.default_dir(), true);
        self.dialog = Some(Dialog::Extract { dir, only });
    }

    fn open_create_dialog(&mut self) {
        let base = self.default_dir();
        self.dialog = Some(Dialog::Create {
            source: base.display().to_string(),
            output: base.join("archive.zip").display().to_string(),
            format: ArchiveFormat::Zip,
        });
    }

    fn handle_keyboard(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.dialog = None;
            }
            return;
        }
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::CTRL, Key::Q) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if i.consume_key(Modifiers::CTRL, Key::O) {
                self.dialog = Some(Dialog::Open(DirBrowser::new(self.default_dir(), false)));
            }
            if i.consume_key(Modifiers::CTRL, Key::N) {
                self.open_create_dialog();
            }
            if i.consume_key(Modifiers::CTRL, Key::E) && self.archive_path.is_some() {
                self.open_extract_dialog(None);
            }
            if i.consume_key(Modifiers::NONE, Key::F1) {
                self.dialog = Some(Dialog::Shortcuts);
            }
            if i.consume_key(Modifiers::NONE, Key::Backspace) && !self.current_dir.is_empty() {
                self.go_up();
            }
        });
    }

    fn settings_menu_contents(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        ui.menu_button(self.t("Skin"), |ui| {
            for theme in Theme::OFFERED {
                if ui
                    .selectable_label(self.settings.theme == theme, self.t(theme.label()))
                    .clicked()
                {
                    self.settings.theme = theme;
                    self.skin = theme.resolve(config::detect_rice());
                    self.apply_theme_and_dark(ctx);
                    self.save_settings();
                    ui.close();
                }
            }
        });
        ui.menu_button(self.t("Appearance"), |ui| {
            let luna = !skin::supports_dark(self.skin);
            for (app, key) in [
                (Appearance::Auto, "Automatic (follow desktop)"),
                (Appearance::Light, "Light"),
                (Appearance::Dark, "Dark"),
            ] {
                let disabled = luna && app == Appearance::Dark;
                let resp = ui.add_enabled(
                    !disabled,
                    egui::Button::selectable(self.settings.appearance == app, self.t(key)),
                );
                if disabled {
                    resp.on_disabled_hover_text(
                        self.t("The Luna skin has no dark variant, like Windows XP."),
                    );
                } else if resp.clicked() {
                    self.settings.appearance = app;
                    self.apply_theme_and_dark(ctx);
                    self.save_settings();
                    ui.close();
                }
            }
        });
        ui.menu_button(self.t("Language"), |ui| {
            for (lang, key) in [
                (Language::Auto, "Automatic"),
                (Language::English, "English"),
                (Language::German, "German"),
            ] {
                if ui
                    .selectable_label(self.settings.language == lang, self.t(key))
                    .clicked()
                {
                    self.settings.language = lang;
                    self.lang = Lang::resolve(lang);
                    self.save_settings();
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui
            .button(format!(
                "{}   {}",
                self.t("Keyboard shortcuts"),
                self.sc("F1")
            ))
            .clicked()
        {
            self.dialog = Some(Dialog::Shortcuts);
            ui.close();
        }
        if ui.button(self.t("About RiceBale")).clicked() {
            self.dialog = Some(Dialog::About);
            ui.close();
        }
        ui.separator();
        if ui
            .button(format!("{}   {}", self.t("Quit"), self.sc("Ctrl+Q")))
            .clicked()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ui.close();
        }
    }

    fn show_win10_chrome(&mut self, ctx: &egui::Context, p: Palette) {
        let has_archive = self.archive_path.is_some();
        let has_sel = !self.selected.is_empty();
        egui::TopBottomPanel::top("rb-win10-bar")
            .exact_height(44.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.menu_bar)
                    .inner_margin(Margin::symmetric(10, 6))
                    .stroke(Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if tool_btn(ui, Icon::Open, self.t("Open"), true, p, false).clicked() {
                        self.dialog =
                            Some(Dialog::Open(DirBrowser::new(self.default_dir(), false)));
                    }
                    let ext_all = tool_btn(
                        ui,
                        Icon::Extract,
                        self.t("Extract all"),
                        has_archive,
                        p,
                        false,
                    );
                    if has_archive && ext_all.clicked() {
                        self.open_extract_dialog(None);
                    } else if !has_archive {
                        ext_all.on_disabled_hover_text(self.t("Open an archive first."));
                    }
                    let ext_sel = tool_btn(
                        ui,
                        Icon::Extract,
                        self.t("Extract selected"),
                        has_sel,
                        p,
                        false,
                    );
                    if has_sel && ext_sel.clicked() {
                        let sel = self.selected.clone();
                        self.open_extract_dialog(Some(sel));
                    } else if !has_sel {
                        ext_sel.on_disabled_hover_text(self.t("Select an entry first."));
                    }
                    if tool_btn(ui, Icon::NewArchive, self.t("New archive"), true, p, false)
                        .clicked()
                    {
                        self.open_create_dialog();
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let more = icon_only_btn(ui, Icon::More, self.t("More"), p, false);
                        let pop_mod = skin::menu_popup_style(self.skin, self.dark);
                        egui::Popup::menu(&more).show(|ui| {
                            pop_mod.apply(ui.style_mut());
                            self.settings_menu_contents(ctx, ui);
                        });
                        let hint = tr(self.lang, "Filter...");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.filter)
                                .hint_text(hint)
                                .desired_width(180.0),
                        );
                    });
                });
            });
        self.show_breadcrumb_bar(ctx, p);
        self.show_status_bar(ctx, p);
    }

    fn show_luna_chrome(&mut self, ctx: &egui::Context, p: Palette) {
        let has_archive = self.archive_path.is_some();
        egui::TopBottomPanel::top("rb-luna-menu")
            .exact_height(24.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.menu_bar)
                    .inner_margin(Margin::symmetric(4, 1))
                    .stroke(Stroke::new(1.0_f32, rgb(0xACA899))),
            )
            .show(ctx, |ui| {
                let bar_mod = skin::menu_bar_style(self.skin, self.dark);
                let pop_mod = skin::menu_popup_style(self.skin, self.dark);
                egui::MenuBar::new().ui(ui, |ui| {
                    bar_mod.apply(ui.style_mut());
                    ui.menu_button(self.t("File"), |ui| {
                        pop_mod.apply(ui.style_mut());
                        if ui
                            .button(format!("{}   {}", self.t("Open..."), self.sc("Ctrl+O")))
                            .clicked()
                        {
                            self.dialog =
                                Some(Dialog::Open(DirBrowser::new(self.default_dir(), false)));
                            ui.close();
                        }
                        if ui
                            .button(format!("{}   {}", self.t("New archive"), self.sc("Ctrl+N")))
                            .clicked()
                        {
                            self.open_create_dialog();
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                has_archive,
                                egui::Button::new(format!(
                                    "{}   {}",
                                    self.t("Extract all"),
                                    self.sc("Ctrl+E")
                                )),
                            )
                            .clicked()
                        {
                            self.open_extract_dialog(None);
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .button(format!("{}   {}", self.t("Quit"), self.sc("Ctrl+Q")))
                            .clicked()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            ui.close();
                        }
                    });
                    ui.menu_button(self.t("View"), |ui| {
                        pop_mod.apply(ui.style_mut());
                        self.settings_menu_contents(ctx, ui);
                    });
                    ui.menu_button(self.t("Help"), |ui| {
                        pop_mod.apply(ui.style_mut());
                        if ui
                            .button(format!(
                                "{}   {}",
                                self.t("Keyboard shortcuts"),
                                self.sc("F1")
                            ))
                            .clicked()
                        {
                            self.dialog = Some(Dialog::Shortcuts);
                            ui.close();
                        }
                        if ui.button(self.t("About RiceBale")).clicked() {
                            self.dialog = Some(Dialog::About);
                            ui.close();
                        }
                    });
                });
            });
        egui::TopBottomPanel::top("rb-luna-toolbar")
            .exact_height(38.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.chrome)
                    .inner_margin(Margin::symmetric(8, 4))
                    .stroke(Stroke::new(1.0_f32, rgb(0xACA899))),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if tool_btn(ui, Icon::Open, self.t("Open"), true, p, false).clicked() {
                        self.dialog =
                            Some(Dialog::Open(DirBrowser::new(self.default_dir(), false)));
                    }
                    if tool_btn(
                        ui,
                        Icon::Extract,
                        self.t("Extract all"),
                        has_archive,
                        p,
                        false,
                    )
                    .clicked()
                    {
                        self.open_extract_dialog(None);
                    }
                    if tool_btn(ui, Icon::NewArchive, self.t("New archive"), true, p, false)
                        .clicked()
                    {
                        self.open_create_dialog();
                    }
                    if tool_btn(
                        ui,
                        Icon::Up,
                        self.t("Up"),
                        !self.current_dir.is_empty(),
                        p,
                        false,
                    )
                    .clicked()
                    {
                        self.go_up();
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let hint = tr(self.lang, "Filter...");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.filter)
                                .hint_text(hint)
                                .desired_width(170.0),
                        );
                    });
                });
            });
        self.show_status_bar(ctx, p);
    }

    fn show_meridian_chrome(&mut self, ctx: &egui::Context, p: Palette) {
        let has_archive = self.archive_path.is_some();
        egui::TopBottomPanel::top("rb-mac-bar")
            .exact_height(46.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.menu_bar)
                    .inner_margin(Margin::symmetric(12, 6))
                    .stroke(Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let title = self
                        .archive_path
                        .as_ref()
                        .and_then(|ap| ap.file_name().and_then(|n| n.to_str()))
                        .unwrap_or("RiceBale");
                    ui.label(RichText::new(title).color(p.text).strong());
                    ui.add_space(10.0);
                    if tool_btn(ui, Icon::Open, self.t("Open"), true, p, true).clicked() {
                        self.dialog =
                            Some(Dialog::Open(DirBrowser::new(self.default_dir(), false)));
                    }
                    if tool_btn(ui, Icon::Extract, self.t("Extract"), has_archive, p, true)
                        .clicked()
                    {
                        self.open_extract_dialog(None);
                    }
                    if tool_btn(ui, Icon::NewArchive, self.t("New archive"), true, p, true)
                        .clicked()
                    {
                        self.open_create_dialog();
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let more = icon_only_btn(ui, Icon::More, self.t("More"), p, true);
                        let pop_mod = skin::menu_popup_style(self.skin, self.dark);
                        egui::Popup::menu(&more).show(|ui| {
                            pop_mod.apply(ui.style_mut());
                            self.settings_menu_contents(ctx, ui);
                        });
                        let hint = tr(self.lang, "Filter...");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.filter)
                                .hint_text(hint)
                                .desired_width(180.0),
                        );
                    });
                });
            });

        // Left archive summary sidebar
        egui::SidePanel::left("rb-mac-sidebar")
            .exact_width(214.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(p.panel_bg)
                    .inner_margin(Margin::symmetric(14, 14))
                    .stroke(Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                if let Some(fmt) = self.archive_format {
                    let german = self.lang == Lang::De;
                    let uncomp = self.total_uncompressed();
                    let ratio = if uncomp > 0 {
                        (self.archive_file_size as f32 / uncomp as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let badge = ui
                        .allocate_exact_size(Vec2::new(56.0, 22.0), Sense::hover())
                        .0;
                    ui.painter()
                        .rect_filled(badge, CornerRadius::same(11), p.accent);
                    ui.painter().text(
                        badge.center(),
                        Align2::CENTER_CENTER,
                        fmt.label(),
                        FontId::proportional(11.5),
                        Color32::WHITE,
                    );
                    ui.add_space(10.0);
                    for (k, v) in [
                        (self.t("Items"), self.file_count().to_string()),
                        (self.t("Uncompressed"), archive::format_size(uncomp, german)),
                        (
                            self.t("Archive size"),
                            archive::format_size(self.archive_file_size, german),
                        ),
                    ] {
                        ui.label(RichText::new(k).color(p.subtle).small());
                        ui.label(RichText::new(v).color(p.text).strong());
                        ui.add_space(8.0);
                    }
                    ui.label(RichText::new(self.t("Compression")).color(p.subtle).small());
                    let bar = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover())
                        .0;
                    ui.painter()
                        .rect_filled(bar, CornerRadius::same(4), p.border);
                    let saved_frac = if uncomp > 0 { 1.0 - ratio } else { 0.0 };
                    let fill_rect = Rect::from_min_size(
                        bar.min,
                        Vec2::new(bar.width() * saved_frac, bar.height()),
                    );
                    ui.painter()
                        .rect_filled(fill_rect, CornerRadius::same(4), p.accent);
                    ui.add_space(4.0);
                    let saved = if uncomp > 0 {
                        ((1.0 - ratio) * 100.0).round() as i32
                    } else {
                        0
                    };
                    ui.label(RichText::new(format!("{saved}%")).color(p.subtle).small());
                    ui.add_space(14.0);
                    let btn = ui.add_sized(
                        [ui.available_width(), 30.0],
                        egui::Button::new(self.t("Extract all")),
                    );
                    btn.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            self.t("Extract all").to_owned(),
                        )
                    });
                    if btn.clicked() {
                        self.open_extract_dialog(None);
                    }
                } else {
                    ui.label(RichText::new(self.t("No archive open")).color(p.subtle));
                }
            });
    }

    fn show_phantom(&mut self, ctx: &egui::Context, p: Palette) {
        let name = self
            .archive_path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        phantom::caption(ctx, "RiceBale", &name, self.lang == Lang::De);
        self.phantom_toolbar(ctx);
        self.phantom_status(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let full = ui.max_rect();
                phantom::backdrop(ui.painter(), full, p.dark);
                let area = full.shrink2(Vec2::new(14.0, 10.0));
                let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(area));
                if self.archive_path.is_none() {
                    self.phantom_empty(ui, p);
                    return;
                }
                self.phantom_crumbs(ui, p);
                ui.add_space(6.0);
                let card = ui.available_rect_before_wrap();
                phantom::card(ui.painter(), card, p.panel_bg, p.border);
                let inner = Rect::from_min_max(card.min, card.max - Vec2::splat(5.0))
                    .shrink2(Vec2::new(10.0, 8.0));
                let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(inner));
                ui.set_clip_rect(inner);
                self.phantom_table(ui, p);
            });
    }

    fn phantom_toolbar(&mut self, ctx: &egui::Context) {
        let has_archive = self.archive_path.is_some();
        let has_sel = !self.selected.is_empty();
        let buttons = [
            ("Open", Tone::Main, true, ""),
            (
                "Extract all",
                Tone::Light,
                has_archive,
                "Open an archive first.",
            ),
            (
                "Extract selected",
                Tone::Light,
                has_sel,
                "Select an entry first.",
            ),
            ("New archive", Tone::Dark, true, ""),
        ];
        // Filter and menu move to a second row when the window is narrow.
        let needed: f32 = buttons
            .iter()
            .map(|(key, ..)| {
                let caps = self.t(key).to_uppercase();
                phantom::text_width(ctx, &caps, phantom::font(ctx, 13.0))
                    + 2.0 * phantom::SKEW
                    + 25.0
            })
            .sum::<f32>()
            + 220.0;
        let wrap = needed > ctx.content_rect().width() - 28.0;
        egui::TopBottomPanel::top("phantom-tools")
            .exact_height(if wrap { 80.0 } else { 44.0 })
            .frame(
                egui::Frame::NONE
                    .fill(phantom::INK)
                    .inner_margin(Margin::symmetric(14, 8)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);
                ui.horizontal(|ui| {
                    for (key, tone, enabled, why) in buttons {
                        let label = self.t(key);
                        let resp = phantom::button(ui, label, label, tone, enabled);
                        if !enabled {
                            resp.on_hover_text(self.t(why));
                        } else if resp.clicked() {
                            match key {
                                "Open" => self.open_open_dialog(),
                                "Extract all" => self.open_extract_dialog(None),
                                "Extract selected" => {
                                    let selected = self.selected.clone();
                                    self.open_extract_dialog(Some(selected));
                                }
                                _ => self.open_create_dialog(),
                            }
                        }
                    }
                    if !wrap {
                        self.phantom_filter(ctx, ui);
                    }
                });
                if wrap {
                    ui.horizontal(|ui| self.phantom_filter(ctx, ui));
                }
            });
    }

    /// Menu button and filter plate, right-aligned in the current row.
    fn phantom_filter(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let size = Vec2::new(ui.available_width(), 28.0);
        let layout = egui::Layout::right_to_left(Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            let more = phantom::button(ui, "•••", self.t("More"), Tone::Dark, true)
                .on_hover_text(self.t("More"));
            let style = skin::menu_popup_style(self.skin, self.dark);
            egui::Popup::menu(&more).show(|ui| {
                style.apply(ui.style_mut());
                self.settings_menu_contents(ctx, ui);
            });
            let width = ui.available_width().min(200.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::hover());
            let line = Stroke::new(2.0_f32, phantom::RED);
            let plate = phantom::slant(rect, phantom::SKEW);
            phantom::quad(ui.painter(), plate, phantom::PAPER, line);
            let inner = rect.shrink2(Vec2::new(12.0, 3.0));
            let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(inner));
            let visuals = ui.visuals_mut();
            visuals.override_text_color = Some(phantom::INK);
            visuals.weak_text_color = Some(phantom::INK.gamma_multiply(0.6));
            visuals.text_cursor.stroke.color = phantom::INK;
            let hint = tr(self.lang, "Filter...");
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .frame(false)
                    .hint_text(hint)
                    .desired_width(inner.width()),
            );
        });
    }

    fn phantom_status(&self, ctx: &egui::Context) {
        let german = self.lang == Lang::De;
        let values = match self.archive_format {
            Some(format) => vec![
                format!("{} {}", self.file_count(), self.t("Items")),
                format!(
                    "{}: {}",
                    self.t("Uncompressed"),
                    archive::format_size(self.total_uncompressed(), german)
                ),
                format!(
                    "{}: {}",
                    self.t("Archive size"),
                    archive::format_size(self.archive_file_size, german)
                ),
                format.label().to_owned(),
            ],
            None => vec![self.t("No archive open").to_owned()],
        };
        egui::TopBottomPanel::bottom("phantom-status")
            .exact_height(30.0)
            .frame(
                egui::Frame::NONE
                    .fill(phantom::INK)
                    .inner_margin(Margin::symmetric(14, 0)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let mut x = rect.left();
                for (index, value) in values.iter().enumerate() {
                    let mut put = |text: &str, color: Color32| {
                        let pos = Pos2::new(x, rect.center().y - 1.0);
                        let font = FontId::proportional(12.0);
                        let room = rect.right() - x;
                        if room > 16.0 {
                            let at = Align2::LEFT_CENTER;
                            let used =
                                phantom::text(ui.painter(), pos, at, text, font, color, room);
                            x = used.right() + 9.0;
                        }
                    };
                    if index > 0 {
                        put("//", phantom::RED_HOT);
                    }
                    put(value, phantom::PAPER);
                }
            });
    }

    /// The path as slanted tags: white parents, the current folder in crimson.
    fn phantom_crumbs(&mut self, ui: &mut egui::Ui, p: Palette) {
        let mut target = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            if !self.current_dir.is_empty() {
                let up = phantom::button(ui, "↑", self.t("Up"), Tone::Dark, true)
                    .on_hover_text(self.t("Up"));
                if up.clicked() {
                    self.go_up();
                }
            }
            let current = self.current_dir.is_empty();
            let root = self.t("Root").to_uppercase();
            let font = phantom::font(ui.ctx(), 13.0);
            if crumb(ui, &root, font, current, p).clicked() {
                target = Some(String::new());
            }
            let mut acc = String::new();
            let count = self.current_dir.split('/').count();
            for (i, part) in self.current_dir.split('/').enumerate() {
                if part.is_empty() {
                    continue;
                }
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(part);
                // Folder names are user data: normal font, own spelling.
                let font = FontId::proportional(13.0);
                if crumb(ui, part, font, i + 1 == count, p).clicked() {
                    target = Some(acc.clone());
                }
            }
        });
        if let Some(dir) = target {
            self.current_dir = dir;
        }
    }

    fn phantom_empty(&mut self, ui: &mut egui::Ui, p: Palette) {
        let area = ui.max_rect();
        let size = Vec2::new(area.width().min(440.0), area.height().min(230.0));
        let card = Rect::from_center_size(area.center(), size);
        phantom::card(ui.painter(), card, p.panel_bg, p.border);
        let mid = card.center().x - 2.0;
        let at = |y: f32| Pos2::new(mid, card.center().y + y);
        let line = Stroke::new(2.0_f32, p.text);
        phantom::star(ui.painter(), at(-68.0), 24.0, phantom::RED, line);
        let width = card.width() - 32.0;
        let head = self.t("No archive open").to_uppercase();
        let font = phantom::fitted(ui.ctx(), &head, 28.0, width);
        let center = Align2::CENTER_CENTER;
        phantom::text(ui.painter(), at(-20.0), center, &head, font, p.text, width);
        phantom::text(
            ui.painter(),
            at(14.0),
            center,
            self.t("Open a ZIP, TAR, TAR.GZ or 7z archive."),
            FontId::proportional(13.0),
            p.subtle,
            width,
        );
        let slot = Rect::from_center_size(at(58.0), Vec2::new(110.0, 30.0));
        let layout = egui::Layout::top_down(Align::Center);
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(slot).layout(layout));
        let label = self.t("Open");
        if phantom::button(ui, label, label, Tone::Main, true).clicked() {
            self.open_open_dialog();
        }
    }

    fn phantom_table(&mut self, ui: &mut egui::Ui, p: Palette) {
        let german = self.lang == Lang::De;
        let rows = self.visible_rows();
        let (header, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
        // Right edges of the three number columns; rows keep a scrollbar gutter.
        let right = header.right() - 20.0;
        let columns = [right - 214.0, right - 108.0, right];
        let name_x = header.left() + 36.0;
        let y = header.center().y - 2.0;
        let title = |x: f32, anchor: Align2, key: &'static str| {
            let text = self.t(key).to_uppercase();
            let font = phantom::font(ui.ctx(), 14.0);
            phantom::text(
                ui.painter(),
                Pos2::new(x, y),
                anchor,
                &text,
                font,
                p.text,
                104.0,
            );
        };
        title(name_x, Align2::LEFT_CENTER, "Name");
        for (x, key) in columns.into_iter().zip(["Size", "Compressed", "Ratio"]) {
            title(x, Align2::RIGHT_CENTER, key);
        }
        ui.painter().hline(
            header.x_range(),
            header.bottom() - 2.0,
            Stroke::new(3.0_f32, phantom::RED),
        );

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for row in rows {
                    let (rect, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
                    let (key, name, is_dir, size, comp) = row_parts(row);
                    let selected = self.selected.contains(&key);
                    resp.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, name.clone())
                    });
                    let painter = ui.painter();
                    let bar = rect.shrink2(Vec2::new(0.0, 1.0));
                    if selected {
                        let plate = phantom::slant(bar, phantom::SKEW);
                        phantom::quad(painter, plate, phantom::RED, Stroke::NONE);
                    } else if resp.hovered() || resp.has_focus() {
                        let plate = phantom::slant(bar, phantom::SKEW);
                        phantom::quad(painter, plate, p.hover, Stroke::NONE);
                    }
                    let fg = if selected { p.sel_fg } else { p.text };
                    let sub = if selected { p.sel_fg } else { p.subtle };
                    let mark = if is_dir && !selected { p.accent } else { sub };
                    let y = rect.center().y;
                    paint_icon(
                        painter,
                        Rect::from_center_size(Pos2::new(rect.left() + 20.0, y), Vec2::splat(14.0)),
                        if is_dir { Icon::Folder } else { Icon::File },
                        Stroke::new(1.4_f32, mark),
                        mark,
                    );
                    let cell = |x: f32, anchor: Align2, text: &str, color: Color32, max: f32| {
                        let font = FontId::proportional(13.0);
                        phantom::text(painter, Pos2::new(x, y), anchor, text, font, color, max);
                    };
                    let room = columns[0] - 90.0 - name_x;
                    cell(name_x, Align2::LEFT_CENTER, &name, fg, room);
                    if !is_dir {
                        let size_text = archive::format_size(size, german);
                        cell(columns[0], Align2::RIGHT_CENTER, &size_text, sub, 90.0);
                    }
                    if let Some(packed) = comp.filter(|_| !is_dir) {
                        let text = archive::format_size(packed, german);
                        cell(columns[1], Align2::RIGHT_CENTER, &text, sub, 100.0);
                        let ratio = ratio_percent(size, packed);
                        let text = ratio.map_or_else(|| "—".to_owned(), |r| format!("{r}%"));
                        cell(columns[2], Align2::RIGHT_CENTER, &text, sub, 48.0);
                        if let Some(ratio) = ratio {
                            let track = Rect::from_min_size(
                                Pos2::new(columns[2] - 92.0, y - 4.0),
                                Vec2::new(40.0, 8.0),
                            );
                            let line = Stroke::new(1.0_f32, sub);
                            let plate = phantom::slant(track, 4.0);
                            phantom::quad(painter, plate, Color32::TRANSPARENT, line);
                            let part = ratio.clamp(0, 100) as f32 / 100.0;
                            if part > 0.0 {
                                let mut filled = track;
                                // The slant adds 4 px; the filled area stays proportional.
                                filled.set_width(4.0 + (track.width() - 4.0) * part);
                                let color = if selected { p.sel_fg } else { phantom::RED };
                                let plate = phantom::slant(filled, 4.0);
                                phantom::quad(painter, plate, color, Stroke::NONE);
                            }
                        }
                    }
                    self.row_clicked(&resp, key, is_dir);
                }
            });
    }

    fn show_breadcrumb_bar(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::top("rb-breadcrumb")
            .exact_height(28.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.chrome)
                    .inner_margin(Margin::symmetric(12, 3))
                    .stroke(Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if !self.current_dir.is_empty() && ui.small_button("↑").clicked() {
                        self.go_up();
                    }
                    if ui
                        .selectable_label(self.current_dir.is_empty(), self.t("Root"))
                        .clicked()
                    {
                        self.current_dir.clear();
                    }
                    if !self.current_dir.is_empty() {
                        let mut acc = String::new();
                        let parts: Vec<String> =
                            self.current_dir.split('/').map(str::to_owned).collect();
                        for (i, part) in parts.iter().enumerate() {
                            if !acc.is_empty() {
                                acc.push('/');
                            }
                            acc.push_str(part);
                            let target = acc.clone();
                            ui.label(RichText::new(">").color(p.subtle).small());
                            if ui.selectable_label(i + 1 == parts.len(), part).clicked() {
                                self.current_dir = target;
                            }
                        }
                    }
                });
            });
    }

    fn show_status_bar(&self, ctx: &egui::Context, p: Palette) {
        let german = self.lang == Lang::De;
        egui::TopBottomPanel::bottom("rb-status")
            .exact_height(24.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.status_bg)
                    .inner_margin(Margin::symmetric(10, 2))
                    .stroke(Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(fmt) = self.archive_format {
                        ui.label(
                            RichText::new(format!(
                                "{} {}  •  {}: {}  •  {}: {}  •  {}",
                                self.file_count(),
                                self.t("Items"),
                                self.t("Uncompressed"),
                                archive::format_size(self.total_uncompressed(), german),
                                self.t("Archive size"),
                                archive::format_size(self.archive_file_size, german),
                                fmt.label()
                            ))
                            .color(p.subtle)
                            .small(),
                        );
                    } else {
                        ui.label(
                            RichText::new(self.t("No archive open"))
                                .color(p.subtle)
                                .small(),
                        );
                    }
                });
            });
    }

    fn show_table(&mut self, ctx: &egui::Context, p: Palette) {
        let german = self.lang == Lang::De;
        let rows = self.visible_rows();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(p.table_bg)
                    .stroke(if self.skin == Theme::Luna {
                        Stroke::new(1.0_f32, p.border)
                    } else {
                        Stroke::NONE
                    }),
            )
            .show(ctx, |ui| {
                if self.archive_path.is_none() {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(self.t("No archive open"))
                                    .size(17.0)
                                    .color(p.text),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(self.t("Open a ZIP, TAR, TAR.GZ or 7z archive."))
                                    .color(p.subtle),
                            );
                        });
                    });
                    return;
                }

                // Header
                let header_rect = ui
                    .allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover())
                    .0;
                ui.painter()
                    .rect_filled(header_rect, CornerRadius::same(0), p.chrome);
                ui.painter().line_segment(
                    [header_rect.left_bottom(), header_rect.right_bottom()],
                    Stroke::new(1.0_f32, p.border),
                );
                let col_size = header_rect.right() - 250.0;
                let col_comp = header_rect.right() - 140.0;
                let col_ratio = header_rect.right() - 56.0;
                ui.painter().text(
                    Pos2::new(header_rect.left() + 34.0, header_rect.center().y),
                    Align2::LEFT_CENTER,
                    self.t("Name"),
                    FontId::proportional(12.5),
                    p.subtle,
                );
                ui.painter().text(
                    Pos2::new(col_size, header_rect.center().y),
                    Align2::RIGHT_CENTER,
                    self.t("Size"),
                    FontId::proportional(12.5),
                    p.subtle,
                );
                ui.painter().text(
                    Pos2::new(col_comp, header_rect.center().y),
                    Align2::RIGHT_CENTER,
                    self.t("Compressed"),
                    FontId::proportional(12.5),
                    p.subtle,
                );
                ui.painter().text(
                    Pos2::new(col_ratio + 42.0, header_rect.center().y),
                    Align2::RIGHT_CENTER,
                    self.t("Ratio"),
                    FontId::proportional(12.5),
                    p.subtle,
                );

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (idx, row) in rows.into_iter().enumerate() {
                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 28.0),
                                Sense::click(),
                            );
                            let (path_key, name, is_dir, size, comp) = row_parts(row);
                            let selected = self.selected.contains(&path_key);
                            resp.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, name.clone())
                            });
                            let bg = if selected {
                                p.sel_bg
                            } else if resp.hovered() {
                                p.hover
                            } else if idx % 2 == 1 {
                                p.row_alt
                            } else {
                                p.table_bg
                            };
                            let fg = if selected { p.sel_fg } else { p.text };
                            let sub = if selected { p.sel_fg } else { p.subtle };
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(if self.skin == Theme::Macos && selected {
                                    4
                                } else {
                                    0
                                }),
                                bg,
                            );
                            paint_icon(
                                ui.painter(),
                                Rect::from_center_size(
                                    Pos2::new(rect.left() + 18.0, rect.center().y),
                                    Vec2::splat(14.0),
                                ),
                                if is_dir { Icon::Folder } else { Icon::File },
                                Stroke::new(
                                    1.4_f32,
                                    if is_dir && !selected { p.accent } else { sub },
                                ),
                                if is_dir && !selected { p.accent } else { sub },
                            );
                            ui.painter().text(
                                Pos2::new(rect.left() + 34.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                name,
                                FontId::proportional(13.0),
                                fg,
                            );
                            if !is_dir {
                                ui.painter().text(
                                    Pos2::new(col_size, rect.center().y),
                                    Align2::RIGHT_CENTER,
                                    archive::format_size(size, german),
                                    FontId::proportional(12.5),
                                    sub,
                                );
                                if let Some(cs) = comp {
                                    ui.painter().text(
                                        Pos2::new(col_comp, rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        archive::format_size(cs, german),
                                        FontId::proportional(12.5),
                                        sub,
                                    );
                                    let ratio = ratio_percent(size, cs)
                                        .map_or_else(|| "—".to_owned(), |r| format!("{r}%"));
                                    ui.painter().text(
                                        Pos2::new(col_ratio + 42.0, rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        ratio,
                                        FontId::proportional(12.5),
                                        sub,
                                    );
                                }
                            }
                            self.row_clicked(&resp, path_key, is_dir);
                        }
                    });
            });
    }

    fn show_dialogs(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        match &mut dialog {
            Dialog::Open(b) => {
                egui::Window::new(self.head("Open archive"))
                    .collapsible(false)
                    .default_size([520.0, 360.0])
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(p.panel_bg)
                            .stroke(Stroke::new(1.0_f32, p.border)),
                    )
                    .show(ctx, |ui| {
                        let mut picked = None;
                        render_browser(ui, b, self.t("Folder"), self.t("Up"), p, &mut picked);
                        ui.separator();
                        if phantom::dialog_button(
                            ui,
                            self.skin == Theme::Phantom,
                            self.t("Cancel"),
                            false,
                        )
                        .clicked()
                        {
                            keep = false;
                        }
                        if let Some(path) = picked {
                            self.open_archive(path);
                            keep = false;
                        }
                    });
            }
            Dialog::Extract { dir, only } => {
                egui::Window::new(self.head("Extract to folder"))
                    .collapsible(false)
                    .default_size([520.0, 380.0])
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(p.panel_bg)
                            .stroke(Stroke::new(1.0_f32, p.border)),
                    )
                    .show(ctx, |ui| {
                        let mut unused = None;
                        render_browser(ui, dir, self.t("Folder"), self.t("Up"), p, &mut unused);
                        ui.separator();
                        ui.horizontal(|ui| {
                            if phantom::dialog_button(
                                ui,
                                self.skin == Theme::Phantom,
                                self.t("Extract"),
                                true,
                            )
                            .clicked()
                                && let Some(ap) = self.archive_path.clone()
                            {
                                let dest = dir.dir.clone();
                                match archive::extract_archive(&ap, &dest, only.as_ref()) {
                                    Ok(n) => {
                                        self.show_toast(format!(
                                            "{} {n}",
                                            self.t("Extracted files:")
                                        ));
                                        keep = false;
                                    }
                                    Err(err) => {
                                        self.show_toast(format!(
                                            "{}: {err}",
                                            self.t("Could not extract archive")
                                        ));
                                        keep = false;
                                    }
                                }
                            }
                            if phantom::dialog_button(
                                ui,
                                self.skin == Theme::Phantom,
                                self.t("Cancel"),
                                false,
                            )
                            .clicked()
                            {
                                keep = false;
                            }
                        });
                    });
            }
            Dialog::Create {
                source,
                output,
                format,
            } => {
                egui::Window::new(self.head("Create archive"))
                    .collapsible(false)
                    .default_size([480.0, 220.0])
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(p.panel_bg)
                            .stroke(Stroke::new(1.0_f32, p.border)),
                    )
                    .show(ctx, |ui| {
                        ui.label(self.t("Source folder or file"));
                        ui.add(
                            egui::TextEdit::singleline(source).desired_width(ui.available_width()),
                        );
                        ui.add_space(6.0);
                        ui.label(self.t("Format"));
                        ui.horizontal(|ui| {
                            for fmt in ArchiveFormat::ALL {
                                if ui.selectable_label(*format == fmt, fmt.label()).clicked() {
                                    *format = fmt;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(self.t("Output file"));
                        ui.add(
                            egui::TextEdit::singleline(output).desired_width(ui.available_width()),
                        );
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if phantom::dialog_button(
                                ui,
                                self.skin == Theme::Phantom,
                                self.t("Create"),
                                true,
                            )
                            .clicked()
                            {
                                let src = PathBuf::from(source.trim());
                                let out = PathBuf::from(output.trim());
                                match archive::create_archive(&[src], &out, *format) {
                                    Ok(n) => {
                                        self.open_archive(out.clone());
                                        self.show_toast(format!(
                                            "{} {n}",
                                            self.t("Created archive:")
                                        ));
                                        keep = false;
                                    }
                                    Err(err) => {
                                        self.show_toast(format!(
                                            "{}: {err}",
                                            self.t("Could not create archive")
                                        ));
                                        keep = false;
                                    }
                                }
                            }
                            if phantom::dialog_button(
                                ui,
                                self.skin == Theme::Phantom,
                                self.t("Cancel"),
                                false,
                            )
                            .clicked()
                            {
                                keep = false;
                            }
                        });
                    });
            }
            Dialog::About => {
                if self.icon_tex.is_none() {
                    self.icon_tex = app_icon().map(|icon| {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [icon.width as usize, icon.height as usize],
                            &icon.rgba,
                        );
                        ctx.load_texture("ricebale-icon", image, egui::TextureOptions::LINEAR)
                    });
                }
                egui::Window::new(self.head("About RiceBale"))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(p.panel_bg)
                            .stroke(Stroke::new(1.0_f32, p.border)),
                    )
                    .show(ctx, |ui| {
                        ui.vertical_centered(|ui| {
                            if self.skin == Theme::Phantom {
                                let at = ui
                                    .allocate_exact_size(Vec2::splat(72.0), Sense::hover())
                                    .0
                                    .center();
                                let line = Stroke::new(2.0_f32, p.text);
                                phantom::star(ui.painter(), at, 36.0, phantom::RED, line);
                                phantom::star(ui.painter(), at, 16.0, phantom::PAPER, Stroke::NONE);
                            } else if let Some(tex) = &self.icon_tex {
                                ui.image((tex.id(), Vec2::splat(72.0)));
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("RiceBale {}", env!("CARGO_PKG_VERSION")))
                                    .strong()
                                    .color(p.text)
                                    .size(16.0),
                            );
                            ui.label(self.t("A small riceable archive manager for RiceBowl."));
                            ui.add_space(10.0);
                            if phantom::dialog_button(
                                ui,
                                self.skin == Theme::Phantom,
                                self.t("OK"),
                                true,
                            )
                            .clicked()
                            {
                                keep = false;
                            }
                        });
                    });
            }
            Dialog::Shortcuts => {
                egui::Window::new(self.head("Keyboard shortcuts"))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(p.panel_bg)
                            .stroke(Stroke::new(1.0_f32, p.border)),
                    )
                    .show(ctx, |ui| {
                        egui::Grid::new("rb-sc")
                            .num_columns(2)
                            .spacing([20.0, 4.0])
                            .show(ui, |ui| {
                                for (k, desc) in [
                                    ("Ctrl+O", "Open archive"),
                                    ("Ctrl+E", "Extract all"),
                                    ("Ctrl+N", "New archive"),
                                    ("Backspace", "Up"),
                                    ("Ctrl+Q", "Quit"),
                                ] {
                                    let key = RichText::new(self.sc(k)).monospace().strong();
                                    ui.label(key.color(p.text));
                                    ui.label(self.t(desc));
                                    ui.end_row();
                                }
                            });
                        ui.add_space(10.0);
                        if phantom::dialog_button(
                            ui,
                            self.skin == Theme::Phantom,
                            self.t("Close"),
                            false,
                        )
                        .clicked()
                        {
                            keep = false;
                        }
                    });
            }
            Dialog::Message { title, text } => {
                egui::Window::new(self.head(title))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                    .frame(
                        egui::Frame::window(&ctx.style())
                            .fill(p.panel_bg)
                            .stroke(Stroke::new(1.0_f32, p.border)),
                    )
                    .show(ctx, |ui| {
                        ui.label(text.as_str());
                        ui.add_space(10.0);
                        if phantom::dialog_button(
                            ui,
                            self.skin == Theme::Phantom,
                            self.t("OK"),
                            true,
                        )
                        .clicked()
                        {
                            keep = false;
                        }
                    });
            }
        }
        if keep {
            self.dialog = Some(dialog);
        }
    }
}

impl eframe::App for RicebaleApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        phantom::fix_input(ctx, raw);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_system_scheme(ctx);
        self.handle_keyboard(ctx);
        self.update_title(ctx);
        let own_frame = self.skin == Theme::Phantom;
        phantom::sync_frame(ctx, own_frame);

        let custom = (self.settings.theme == Theme::System)
            .then_some(self.active_theme.as_ref())
            .flatten();
        let p = skin::palette_with_override(self.skin, self.dark, custom);
        match self.skin {
            Theme::Luna => self.show_luna_chrome(ctx, p),
            Theme::Macos => self.show_meridian_chrome(ctx, p),
            Theme::Phantom => self.show_phantom(ctx, p),
            _ => self.show_win10_chrome(ctx, p),
        }
        if self.skin != Theme::Phantom {
            self.show_table(ctx, p);
        }
        self.show_dialogs(ctx, p);

        if let Some((msg, until)) = &self.toast {
            if Instant::now() < *until {
                let sr = ctx.content_rect();
                let pill = Rect::from_center_size(
                    Pos2::new(sr.center().x, sr.bottom() - 36.0),
                    Vec2::new((msg.len() as f32 * 7.2 + 28.0).min(sr.width() - 28.0), 28.0),
                );
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("rb-toast"),
                ));
                let pill = if self.skin == Theme::Phantom {
                    // Above the status strip.
                    let pill = pill.translate(Vec2::new(0.0, -14.0));
                    let line = Stroke::new(2.0_f32, phantom::RED);
                    let plate = phantom::slant(pill, phantom::SKEW);
                    phantom::quad(&painter, plate, phantom::INK, line);
                    pill
                } else {
                    let shade = Color32::from_black_alpha(190);
                    painter.rect_filled(pill, CornerRadius::same(6), shade);
                    pill
                };
                painter.text(
                    pill.center(),
                    Align2::CENTER_CENTER,
                    msg,
                    FontId::proportional(12.5),
                    Color32::WHITE,
                );
            } else {
                self.toast = None;
            }
        }

        if own_frame {
            phantom::edges(ctx);
        }

        if let Some(started) = self.bench_started.take() {
            eprintln!("first_frame_ms={}", started.elapsed().as_millis());
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Path, shown name, folder flag, size and packed size of a table row.
fn row_parts(row: ViewRow) -> (String, String, bool, u64, Option<u64>) {
    match row {
        ViewRow::Dir { full_path, name } => (full_path, name, true, 0, None),
        ViewRow::File { entry, name } => {
            (entry.path, name, false, entry.size, entry.compressed_size)
        }
    }
}

/// Space saved in percent; unknown for empty files.
fn ratio_percent(size: u64, packed: u64) -> Option<i32> {
    (size > 0).then(|| ((1.0 - packed as f64 / size as f64) * 100.0).round() as i32)
}

/// One slanted breadcrumb tag; the current folder is crimson.
fn crumb(
    ui: &mut egui::Ui,
    label: &str,
    font: FontId,
    current: bool,
    p: Palette,
) -> egui::Response {
    let max = 220.0;
    let width = phantom::text_width(ui.ctx(), label, font.clone()).min(max) + 30.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label.to_owned()));
    let (fill, ink) = if current {
        (phantom::RED, phantom::PAPER)
    } else if resp.hovered() || resp.has_focus() {
        (phantom::COAL, phantom::PAPER)
    } else {
        (phantom::PAPER, phantom::INK)
    };
    let body = rect.shrink2(Vec2::new(1.0, 3.0));
    let line = if current { p.border } else { phantom::INK };
    let line = Stroke::new(2.0_f32, line);
    phantom::quad(ui.painter(), phantom::slant(body, 6.0), fill, line);
    let center = Align2::CENTER_CENTER;
    phantom::text(ui.painter(), body.center(), center, label, font, ink, max);
    resp.on_hover_text(label)
}

fn render_browser(
    ui: &mut egui::Ui,
    b: &mut DirBrowser,
    folder_lbl: &str,
    up_lbl: &str,
    p: Palette,
    picked_file: &mut Option<PathBuf>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(folder_lbl).color(p.subtle));
        let te = ui.add(
            egui::TextEdit::singleline(&mut b.dir_text).desired_width(ui.available_width() - 60.0),
        );
        if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            b.enter(PathBuf::from(b.dir_text.clone()));
        }
        if ui.button(up_lbl).clicked()
            && let Some(parent) = b.dir.parent()
        {
            b.enter(parent.to_path_buf());
        }
    });
    if let Some(err) = &b.error {
        ui.label(RichText::new(err).color(p.error));
    }
    ui.separator();
    egui::ScrollArea::vertical()
        .max_height(240.0)
        .show(ui, |ui| {
            for (name, is_dir) in b.entries.clone() {
                let prefix = if is_dir { "[DIR] " } else { "" };
                if ui
                    .selectable_label(false, format!("{prefix}{name}"))
                    .clicked()
                {
                    let next = b.dir.join(&name);
                    if is_dir {
                        b.enter(next);
                    } else {
                        *picked_file = Some(next);
                    }
                }
            }
        });
}

fn tool_btn(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    p: Palette,
    pill: bool,
) -> egui::Response {
    let w = (label.chars().count() as f32 * 7.2 + 34.0).max(66.0);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(w, 28.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label.to_owned()));
    let radius = CornerRadius::same(if pill { 6 } else { 2 });
    let fill = if !enabled {
        Color32::TRANSPARENT
    } else if resp.hovered() {
        p.hover
    } else if pill {
        if p.dark {
            rgb(0x363638)
        } else {
            Color32::WHITE
        }
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT || pill {
        ui.painter().rect_filled(rect, radius, fill);
    }
    if pill {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, p.border),
            StrokeKind::Inside,
        );
    }
    let fg = if enabled {
        p.text
    } else {
        p.subtle.gamma_multiply(0.45)
    };
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            Pos2::new(rect.left() + 14.0, rect.center().y),
            Vec2::splat(13.0),
        ),
        icon,
        Stroke::new(1.4_f32, fg),
        fg,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        fg,
    );
    resp
}

fn icon_only_btn(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    p: Palette,
    pill: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 26.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label.to_owned()));
    let radius = CornerRadius::same(if pill { 6 } else { 2 });
    if resp.hovered() || pill {
        let fill = if resp.hovered() {
            p.hover
        } else if p.dark {
            rgb(0x363638)
        } else {
            Color32::WHITE
        };
        ui.painter().rect_filled(rect, radius, fill);
        if pill {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(1.0_f32, p.border),
                StrokeKind::Inside,
            );
        }
    }
    paint_icon(
        ui.painter(),
        rect.shrink(6.0),
        icon,
        Stroke::new(1.5_f32, p.text),
        p.text,
    );
    resp.on_hover_text(label)
}

fn paint_icon(painter: &egui::Painter, r: Rect, icon: Icon, stroke: Stroke, fill: Color32) {
    let c = r.center();
    let hw = r.width() * 0.44;
    let hh = r.height() * 0.42;
    match icon {
        Icon::Open | Icon::Folder => {
            let b = Rect::from_center_size(c + Vec2::new(0.0, 1.0), Vec2::new(hw * 2.0, hh * 1.45));
            painter.rect_stroke(b, CornerRadius::same(1), stroke, StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(b.left(), b.top()),
                    Pos2::new(b.left() + b.width() * 0.42, b.top() - 2.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(b.left() + b.width() * 0.42, b.top() - 2.5),
                    Pos2::new(b.left() + b.width() * 0.55, b.top()),
                ],
                stroke,
            );
        }
        Icon::File => {
            let b = Rect::from_center_size(c, Vec2::new(hw * 1.45, hh * 1.85));
            painter.rect_stroke(b, CornerRadius::same(1), stroke, StrokeKind::Middle);
            painter.line_segment(
                [
                    Pos2::new(b.left() + 2.5, c.y - 1.5),
                    Pos2::new(b.right() - 2.5, c.y - 1.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(b.left() + 2.5, c.y + 2.0),
                    Pos2::new(b.right() - 2.5, c.y + 2.0),
                ],
                stroke,
            );
        }
        Icon::Extract => {
            painter.line_segment(
                [Pos2::new(c.x, c.y - hh), Pos2::new(c.x, c.y + hh * 0.4)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x - 3.5, c.y), Pos2::new(c.x, c.y + hh * 0.4)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + 3.5, c.y), Pos2::new(c.x, c.y + hh * 0.4)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x - hw, c.y + hh), Pos2::new(c.x + hw, c.y + hh)],
                stroke,
            );
        }
        Icon::NewArchive => {
            painter.line_segment([Pos2::new(c.x - hw, c.y), Pos2::new(c.x + hw, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - hh), Pos2::new(c.x, c.y + hh)], stroke);
        }
        Icon::Up => {
            painter.line_segment([Pos2::new(c.x, c.y + hh), Pos2::new(c.x, c.y - hh)], stroke);
            painter.line_segment(
                [
                    Pos2::new(c.x - 3.5, c.y - hh + 3.5),
                    Pos2::new(c.x, c.y - hh),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x + 3.5, c.y - hh + 3.5),
                    Pos2::new(c.x, c.y - hh),
                ],
                stroke,
            );
        }
        Icon::More => {
            for dx in [-4.5, 0.0, 4.5] {
                painter.circle_filled(Pos2::new(c.x + dx, c.y), 1.4, fill);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_is_the_saved_share_and_unknown_for_empty_files() {
        assert_eq!(ratio_percent(200, 50), Some(75));
        assert_eq!(ratio_percent(100, 110), Some(-10));
        assert_eq!(ratio_percent(0, 8), None);
    }

    #[test]
    fn every_ui_string_has_a_german_translation() {
        let full = include_str!("ui.rs");
        let source = &full[..full.find("#[cfg(test)]").unwrap()];
        let mut missing = Vec::new();
        for marker in ["tr(", "self.t("] {
            let mut rest = source;
            while let Some(pos) = rest.find(marker) {
                rest = &rest[pos + marker.len()..];
                let head: String = rest
                    .chars()
                    .take_while(|c| *c != '"' && *c != ')')
                    .collect();
                let is_call = head
                    .chars()
                    .all(|c| c.is_alphanumeric() || c.is_whitespace() || "_.,".contains(c));
                let needs_lang = marker == "tr(";
                if !is_call
                    || rest[head.len()..].starts_with(')')
                    || (needs_lang && !head.contains(','))
                {
                    continue;
                }
                let literal = &rest[head.len() + 1..];
                let key = &literal[..literal.find('"').unwrap()];
                if key.is_empty() || key.contains('\\') {
                    continue;
                }
                if !crate::i18n::has_german(key) {
                    missing.push(key.to_owned());
                }
            }
        }
        for key in [
            "Automatic (follow desktop)",
            "Light",
            "Dark",
            "Automatic",
            "English",
            "German",
            "Could not open archive",
            "Open archive",
            "Extract all",
            "New archive",
            "Up",
            "Quit",
        ] {
            if !crate::i18n::has_german(key) {
                missing.push(key.to_owned());
            }
        }
        for theme in Theme::OFFERED {
            if !crate::i18n::has_german(theme.label()) {
                missing.push(theme.label().to_owned());
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "untranslated: {missing:?}");
    }
}
