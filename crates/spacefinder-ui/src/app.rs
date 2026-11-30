use crate::config::AppConfig;
use crate::i18n::{fmt1, fmt2, fmt3, fmt5, Language, Translations};
use crate::theme::{
    apply_modern_style, category_legend, fill_color_for_rect, header_color_for_dir,
    is_node_in_set, load_system_fonts, muted_text_color_for_bg, palette, text_color_for_bg,
    ColorMode, ThemeMode,
};
use crossbeam_channel::{unbounded, Receiver};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Key, Margin, PointerButton, Pos2,
    Rect as EguiRect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use spacefinder_core::{
    compute_treemap, format_bytes, format_count, layout::hit_test, scan_directory, FileTree,
    LayoutConfig, LayoutRect, NodeId, Rect, ScanError, ScanOptions, ScanProgress, SizeMode,
};
use spacefinder_platform::{
    delete_permanently, list_mounted_volumes, move_to_trash, open_path, open_terminal_at,
    pick_folder, reveal_in_file_manager, MountInfo,
};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

enum ScanKind {
    Full,
    Subtree(NodeId),
}

struct ActiveScan {
    kind: ScanKind,
    target_path: PathBuf,
    cancel: Arc<AtomicBool>,
    progress_rx: Receiver<ScanProgress>,
    result_rx: Receiver<Result<FileTree, ScanError>>,
    last_progress: Option<ScanProgress>,
}

#[derive(Clone, Debug)]
struct DeletePrompt {
    node_id: NodeId,
    path: PathBuf,
    size: u64,
    permanent: bool,
}

pub struct SpaceFinderApp {
    config: AppConfig,
    tr: Translations,
    volumes: Vec<MountInfo>,
    tree: Option<FileTree>,
    zoom_root: Option<NodeId>,
    selected_node: Option<NodeId>,
    hovered_node: Option<NodeId>,
    hovered_free_space: bool,
    hover_pos: Option<Pos2>,

    // Cached treemap layout
    cached_layout: Vec<LayoutRect>,
    cached_canvas_size: Vec2,
    layout_dirty: bool,

    // Active background scan
    active_scan: Option<ActiveScan>,

    // Search & filter
    search_open: bool,
    search_query: String,
    search_matches: HashSet<NodeId>,
    search_match_list: Vec<NodeId>,
    focus_search_next: bool,

    // Modals & notifications
    delete_prompt: Option<DeletePrompt>,
    context_target: Option<NodeId>,
    status_toast: Option<(String, f64)>,
}

impl SpaceFinderApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        let config = AppConfig::load();
        let tr = Translations::load(config.language);
        load_system_fonts(&cc.egui_ctx);
        apply_modern_style(&cc.egui_ctx, config.theme);

        let mut app = Self {
            config,
            tr,
            volumes: list_mounted_volumes(),
            tree: None,
            zoom_root: None,
            selected_node: None,
            hovered_node: None,
            hovered_free_space: false,
            hover_pos: None,
            cached_layout: Vec::new(),
            cached_canvas_size: Vec2::ZERO,
            layout_dirty: true,
            active_scan: None,
            search_open: false,
            search_query: String::new(),
            search_matches: HashSet::new(),
            search_match_list: Vec::new(),
            focus_search_next: false,
            delete_prompt: None,
            context_target: None,
            status_toast: None,
        };

        if let Some(path) = initial_path {
            app.start_full_scan(path, &cc.egui_ctx);
        }

        app
    }

    fn set_language(&mut self, lang: Language) {
        self.config.language = lang;
        self.tr = Translations::load(lang);
        self.config.save();
    }

    fn set_toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), ctx.input(|i| i.time) + 4.5));
    }

    fn start_full_scan(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.cancel_active_scan();
        let cancel = Arc::new(AtomicBool::new(false));
        let (progress_tx, progress_rx) = unbounded();
        let (result_tx, result_rx) = unbounded();
        let options = ScanOptions {
            one_file_system: self.config.one_file_system,
            follow_symlinks: false,
            query_free_space: true,
        };
        let scan_path = path.clone();
        let cancel_clone = cancel.clone();
        let egui_ctx = ctx.clone();

        thread::spawn(move || {
            let res = scan_directory(&scan_path, options, cancel_clone, Some(progress_tx));
            let _ = result_tx.send(res);
            egui_ctx.request_repaint();
        });

        self.active_scan = Some(ActiveScan {
            kind: ScanKind::Full,
            target_path: path,
            cancel,
            progress_rx,
            result_rx,
            last_progress: None,
        });
    }

    fn start_subtree_rescan(&mut self, target_id: NodeId, ctx: &egui::Context) {
        let Some(tree) = &self.tree else {
            return;
        };
        let path = tree.full_path(target_id);
        if target_id == tree.root {
            self.start_full_scan(path, ctx);
            return;
        }

        self.cancel_active_scan();
        let cancel = Arc::new(AtomicBool::new(false));
        let (progress_tx, progress_rx) = unbounded();
        let (result_tx, result_rx) = unbounded();
        let options = ScanOptions {
            one_file_system: self.config.one_file_system,
            follow_symlinks: false,
            query_free_space: true,
        };
        let scan_path = path.clone();
        let cancel_clone = cancel.clone();
        let egui_ctx = ctx.clone();

        thread::spawn(move || {
            let res = scan_directory(&scan_path, options, cancel_clone, Some(progress_tx));
            let _ = result_tx.send(res);
            egui_ctx.request_repaint();
        });

        self.active_scan = Some(ActiveScan {
            kind: ScanKind::Subtree(target_id),
            target_path: path,
            cancel,
            progress_rx,
            result_rx,
            last_progress: None,
        });
    }

    fn cancel_active_scan(&mut self) {
        if let Some(scan) = self.active_scan.take() {
            scan.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn poll_active_scan(&mut self, ctx: &egui::Context) {
        let mut finished: Option<(ScanKind, Result<FileTree, ScanError>)> = None;

        if let Some(scan) = &mut self.active_scan {
            while let Ok(p) = scan.progress_rx.try_recv() {
                scan.last_progress = Some(p);
            }
            if let Ok(res) = scan.result_rx.try_recv() {
                let kind = match scan.kind {
                    ScanKind::Full => ScanKind::Full,
                    ScanKind::Subtree(id) => ScanKind::Subtree(id),
                };
                finished = Some((kind, res));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        }

        if let Some((kind, result)) = finished {
            self.active_scan = None;
            match result {
                Ok(mut new_tree) => {
                    new_tree.sort_by_size(self.config.size_mode);
                    match kind {
                        ScanKind::Full => {
                            let root = new_tree.root;
                            let dur = new_tree.scan_duration_ms;
                            let files = new_tree.node(root).file_count;
                            self.tree = Some(new_tree);
                            self.zoom_root = Some(root);
                            self.selected_node = Some(root);
                            self.hovered_node = None;
                            self.layout_dirty = true;
                            self.refresh_search();
                            let msg = fmt2(
                                &self.tr.scan_done_toast,
                                &dur.to_string(),
                                &format_count(files as u64),
                            );
                            self.set_toast(ctx, msg);
                        }
                        ScanKind::Subtree(target_id) => {
                            if let Some(tree) = &mut self.tree {
                                tree.replace_subtree(target_id, new_tree, self.config.size_mode);
                                self.layout_dirty = true;
                                self.refresh_search();
                                let msg = self.tr.scan_subtree_done_toast.clone();
                                self.set_toast(ctx, msg);
                            }
                        }
                    }
                }
                Err(ScanError::Cancelled) => {
                    let msg = self.tr.scan_cancelled_toast.clone();
                    self.set_toast(ctx, msg);
                }
                Err(e) => {
                    let msg = fmt1(&self.tr.scan_error_toast, &e.to_string());
                    self.set_toast(ctx, msg);
                }
            }
        }
    }

    fn zoom_in(&mut self, id: NodeId) {
        if let Some(tree) = &self.tree {
            if tree.node(id).is_dir() && !tree.node(id).is_deleted() {
                self.zoom_root = Some(id);
                self.selected_node = Some(id);
                self.layout_dirty = true;
                self.refresh_search();
            }
        }
    }

    fn zoom_out(&mut self) {
        if let (Some(tree), Some(zroot)) = (&self.tree, self.zoom_root) {
            if let Some(parent) = tree.node(zroot).parent {
                self.zoom_root = Some(parent);
                self.selected_node = Some(zroot);
                self.layout_dirty = true;
                self.refresh_search();
            }
        }
    }

    fn zoom_full(&mut self) {
        if let Some(tree) = &self.tree {
            self.zoom_root = Some(tree.root);
            self.selected_node = Some(tree.root);
            self.layout_dirty = true;
            self.refresh_search();
        }
    }

    fn refresh_search(&mut self) {
        self.search_matches.clear();
        self.search_match_list.clear();
        if self.search_query.trim().is_empty() {
            return;
        }
        if let (Some(tree), Some(zroot)) = (&self.tree, self.zoom_root) {
            let found = tree.search(&self.search_query, zroot, 500);
            for &id in &found {
                self.search_matches.insert(id);
            }
            self.search_match_list = found;
        }
    }

    fn open_folder_dialog(&mut self, ctx: &egui::Context) {
        if let Some(folder) = pick_folder(&self.tr.dialog_pick_folder) {
            self.start_full_scan(folder, ctx);
        }
    }

    fn request_delete(&mut self, id: NodeId, permanent: bool) {
        let Some(tree) = &self.tree else {
            return;
        };
        if id == tree.root {
            return;
        }
        self.delete_prompt = Some(DeletePrompt {
            node_id: id,
            path: tree.full_path(id),
            size: tree.node(id).size(self.config.size_mode),
            permanent,
        });
    }

    fn execute_delete(&mut self, prompt: DeletePrompt, ctx: &egui::Context) {
        let res = if prompt.permanent {
            delete_permanently(&prompt.path)
        } else {
            move_to_trash(&prompt.path)
        };
        match res {
            Ok(()) => {
                if let Some(tree) = &mut self.tree {
                    tree.mark_deleted(prompt.node_id);
                    if self.zoom_root == Some(prompt.node_id) {
                        self.zoom_root = tree.node(prompt.node_id).parent.or(Some(tree.root));
                    }
                    if self.selected_node == Some(prompt.node_id) {
                        self.selected_node = tree.node(prompt.node_id).parent;
                    }
                    self.layout_dirty = true;
                    self.refresh_search();
                }
                let template = if prompt.permanent {
                    &self.tr.toast_deleted
                } else {
                    &self.tr.toast_trashed
                };
                let msg = fmt1(template, &prompt.path.display().to_string());
                self.set_toast(ctx, msg);
            }
            Err(e) => {
                let msg = fmt1(&self.tr.toast_error, &e.to_string());
                self.set_toast(ctx, msg);
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.search_open = false;
                self.search_query.clear();
                self.refresh_search();
            }
            return;
        }

        let open_folder = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::O));
        let open_search = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::F));
        let zoom_out = ctx.input(|i| {
            i.key_pressed(Key::Backspace)
                || (i.modifiers.alt && i.key_pressed(Key::ArrowUp))
                || i.pointer.button_pressed(PointerButton::Extra1)
        });
        let zoom_full = ctx.input(|i| i.key_pressed(Key::Home));
        let zoom_in = ctx.input(|i| i.key_pressed(Key::Enter));
        let rescan = ctx.input(|i| i.key_pressed(Key::F5));
        let delete = ctx.input(|i| i.key_pressed(Key::Delete));
        let shift = ctx.input(|i| i.modifiers.shift);
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));

        if open_folder {
            self.open_folder_dialog(ctx);
        } else if open_search {
            self.search_open = true;
            self.focus_search_next = true;
        } else if escape {
            self.delete_prompt = None;
            if self.search_open {
                self.search_open = false;
                self.search_query.clear();
                self.refresh_search();
            }
        } else if zoom_out {
            self.zoom_out();
        } else if zoom_full {
            self.zoom_full();
        } else if zoom_in {
            if let Some(sel) = self.selected_node {
                self.zoom_in(sel);
            }
        } else if rescan {
            if let Some(zroot) = self.zoom_root {
                self.start_subtree_rescan(zroot, ctx);
            }
        } else if delete {
            if let Some(sel) = self.selected_node {
                self.request_delete(sel, shift);
            }
        }
    }

    fn render_header(&mut self, ctx: &egui::Context) {
        let pal = palette(self.config.theme);
        let mut new_lang: Option<Language> = None;

        egui::TopBottomPanel::top("header_bar")
            .frame(
                Frame::new()
                    .fill(pal.bg_panel)
                    .inner_margin(Margin::symmetric(14, 9))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Brand mark
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter()
                        .circle_filled(dot_rect.center(), 4.5, pal.accent);
                    ui.label(RichText::new("SpaceFinder").strong().size(15.0));

                    ui.add_space(10.0);

                    // Primary action button
                    let open_btn = egui::Button::new(
                        RichText::new(&self.tr.btn_open)
                            .color(Color32::WHITE)
                            .strong(),
                    )
                    .fill(pal.accent)
                    .corner_radius(CornerRadius::same(7));
                    if ui
                        .add(open_btn)
                        .on_hover_text(&self.tr.btn_open_tooltip)
                        .clicked()
                    {
                        self.open_folder_dialog(ctx);
                    }

                    if ui
                        .add(
                            egui::Button::new(&self.tr.btn_volumes)
                                .corner_radius(CornerRadius::same(7)),
                        )
                        .on_hover_text(&self.tr.btn_volumes_tooltip)
                        .clicked()
                    {
                        self.volumes = list_mounted_volumes();
                        self.tree = None;
                        self.zoom_root = None;
                        self.cached_layout.clear();
                    }

                    if self.tree.is_some() {
                        let can_zoom_out = self
                            .tree
                            .as_ref()
                            .zip(self.zoom_root)
                            .map(|(t, id)| t.node(id).parent.is_some())
                            .unwrap_or(false);

                        if ui
                            .add_enabled(
                                can_zoom_out,
                                egui::Button::new(format!("‹ {}", self.tr.btn_back))
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .on_hover_text(&self.tr.btn_back_tooltip)
                            .clicked()
                        {
                            self.zoom_out();
                        }

                        if icon_refresh_button(ui, self.active_scan.is_none(), pal.text_primary)
                            .on_hover_text(&self.tr.btn_rescan_tooltip)
                            .clicked()
                        {
                            if let Some(zroot) = self.zoom_root {
                                self.start_subtree_rescan(zroot, ctx);
                            }
                        }
                    }

                    // Right-aligned modern controls
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Options popover menu
                        ui.menu_button(RichText::new(&self.tr.btn_options), |ui| {
                            ui.set_min_width(240.0);
                            ui.label(
                                RichText::new(&self.tr.opt_display)
                                    .small()
                                    .color(pal.text_muted),
                            );
                            if ui
                                .checkbox(
                                    &mut self.config.show_free_space,
                                    &self.tr.opt_show_free_space,
                                )
                                .changed()
                            {
                                self.layout_dirty = true;
                                self.config.save();
                            }
                            if ui
                                .checkbox(&mut self.config.one_file_system, &self.tr.opt_one_fs)
                                .changed()
                            {
                                self.config.save();
                            }

                            ui.separator();
                            ui.label(
                                RichText::new(&self.tr.opt_size_calc)
                                    .small()
                                    .color(pal.text_muted),
                            );
                            let mut size_changed = false;
                            if ui
                                .radio_value(
                                    &mut self.config.size_mode,
                                    SizeMode::Allocated,
                                    &self.tr.opt_size_allocated,
                                )
                                .changed()
                            {
                                size_changed = true;
                            }
                            if ui
                                .radio_value(
                                    &mut self.config.size_mode,
                                    SizeMode::Apparent,
                                    &self.tr.opt_size_apparent,
                                )
                                .changed()
                            {
                                size_changed = true;
                            }
                            if size_changed {
                                if let Some(tree) = &mut self.tree {
                                    tree.sort_by_size(self.config.size_mode);
                                }
                                self.layout_dirty = true;
                                self.config.save();
                            }

                            ui.separator();
                            ui.label(
                                RichText::new(&self.tr.opt_theme)
                                    .small()
                                    .color(pal.text_muted),
                            );
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(
                                        self.config.theme == ThemeMode::Dark,
                                        &self.tr.opt_theme_dark,
                                    )
                                    .clicked()
                                {
                                    self.config.theme = ThemeMode::Dark;
                                    apply_modern_style(ctx, ThemeMode::Dark);
                                    self.config.save();
                                }
                                if ui
                                    .selectable_label(
                                        self.config.theme == ThemeMode::Light,
                                        &self.tr.opt_theme_light,
                                    )
                                    .clicked()
                                {
                                    self.config.theme = ThemeMode::Light;
                                    apply_modern_style(ctx, ThemeMode::Light);
                                    self.config.save();
                                }
                            });

                            ui.separator();
                            ui.label(
                                RichText::new(&self.tr.opt_language)
                                    .small()
                                    .color(pal.text_muted),
                            );
                            for lang in Language::all() {
                                let label = lang.native_name(&self.tr);
                                if ui
                                    .selectable_label(self.config.language == lang, label)
                                    .clicked()
                                {
                                    new_lang = Some(lang);
                                }
                            }
                        });

                        // Sidebar toggle
                        if self.tree.is_some() {
                            let sb_active = self.config.show_sidebar;
                            let sb_btn = egui::Button::new(&self.tr.btn_list)
                                .fill(if sb_active {
                                    pal.accent_soft
                                } else {
                                    pal.bg_elevated
                                })
                                .corner_radius(CornerRadius::same(7));
                            if ui
                                .add(sb_btn)
                                .on_hover_text(&self.tr.btn_list_tooltip)
                                .clicked()
                            {
                                self.config.show_sidebar = !self.config.show_sidebar;
                                self.layout_dirty = true;
                                self.config.save();
                            }

                            // Search toggle
                            let s_btn = egui::Button::new(&self.tr.btn_search)
                                .fill(if self.search_open {
                                    pal.accent_soft
                                } else {
                                    pal.bg_elevated
                                })
                                .corner_radius(CornerRadius::same(7));
                            if ui
                                .add(s_btn)
                                .on_hover_text(&self.tr.btn_search_tooltip)
                                .clicked()
                            {
                                self.search_open = !self.search_open;
                                if self.search_open {
                                    self.focus_search_next = true;
                                } else {
                                    self.search_query.clear();
                                    self.refresh_search();
                                }
                            }

                            // Modern segmented pill selector for ColorMode
                            Frame::new()
                                .fill(pal.bg_canvas)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(3))
                                .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for mode in
                                        [ColorMode::Age, ColorMode::FileType, ColorMode::Depth]
                                    {
                                        let selected = self.config.color_mode == mode;
                                        let btn = egui::Button::new(
                                            RichText::new(mode.short_label(&self.tr))
                                                .small()
                                                .color(if selected {
                                                    Color32::WHITE
                                                } else {
                                                    pal.text_muted
                                                }),
                                        )
                                        .fill(if selected {
                                            pal.accent
                                        } else {
                                            Color32::TRANSPARENT
                                        })
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(6));
                                        if ui.add(btn).clicked() {
                                            self.config.color_mode = mode;
                                            self.config.save();
                                        }
                                    }
                                });
                        }
                    });
                });

                // Sub-bar: Breadcrumbs + legend + optional search + active scan banner
                let mut breadcrumb_jump: Option<NodeId> = None;
                if let (Some(tree), Some(zroot)) = (&self.tree, self.zoom_root) {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        // Breadcrumb pill container
                        Frame::new()
                            .fill(pal.bg_canvas)
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(Margin::symmetric(8, 3))
                            .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let chain = tree.ancestors(zroot);
                                for (idx, &cid) in chain.iter().enumerate() {
                                    if idx > 0 {
                                        ui.label(RichText::new("›").color(pal.text_muted));
                                    }
                                    let label = if idx == 0 {
                                        tree.root_path.to_string_lossy().into_owned()
                                    } else {
                                        tree.name(cid).to_string()
                                    };
                                    let is_current = cid == zroot;
                                    let text = if is_current {
                                        RichText::new(label).strong().small()
                                    } else {
                                        RichText::new(label).color(pal.text_muted).small()
                                    };
                                    let resp = ui.add(
                                        egui::Button::new(text)
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE),
                                    );
                                    if resp.clicked() && !is_current {
                                        breadcrumb_jump = Some(cid);
                                    }
                                }
                            });

                        // Right side: color legend or summary pill
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let legend =
                                category_legend(self.config.color_mode, self.config.theme, &self.tr);
                            if !legend.is_empty() {
                                for (name, color) in legend.into_iter().rev() {
                                    ui.label(RichText::new(name).small().color(pal.text_muted));
                                    let (rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                                    ui.painter().circle_filled(rect.center(), 4.5, color);
                                }
                            } else {
                                let zn = tree.node(zroot);
                                let summary = fmt3(
                                    &self.tr.summary_stats,
                                    &format_bytes(zn.size(self.config.size_mode)),
                                    &format_count(zn.file_count as u64),
                                    &format_count(zn.dir_count as u64),
                                );
                                ui.label(RichText::new(summary).small().color(pal.text_muted));
                            }
                        });
                    });
                }
                if let Some(target) = breadcrumb_jump {
                    self.zoom_in(target);
                }

                if self.search_open {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&self.tr.filter_label)
                                .small()
                                .color(pal.text_muted),
                        );
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.search_query)
                                .desired_width(300.0)
                                .hint_text(&self.tr.filter_hint),
                        );
                        if self.focus_search_next {
                            resp.request_focus();
                            self.focus_search_next = false;
                        }
                        if resp.changed() {
                            self.refresh_search();
                        }
                        if !self.search_query.is_empty() {
                            let res_txt = fmt1(
                                &self.tr.filter_results,
                                &self.search_match_list.len().to_string(),
                            );
                            ui.label(RichText::new(res_txt).small().color(pal.accent));
                            if ui.button("×").clicked() {
                                self.search_query.clear();
                                self.refresh_search();
                            }
                        }
                    });
                }

                if let Some(scan) = &self.active_scan {
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(pal.accent_soft)
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                if let Some(p) = &scan.last_progress {
                                    let txt = fmt3(
                                        &self.tr.scan_progress,
                                        &format_count(p.files_scanned),
                                        &format_bytes(p.bytes_allocated),
                                        &truncate_middle(&p.current_path, 65),
                                    );
                                    ui.label(RichText::new(txt).small());
                                } else {
                                    let txt = fmt1(
                                        &self.tr.scan_starting,
                                        &scan.target_path.display().to_string(),
                                    );
                                    ui.label(RichText::new(txt).small());
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button(&self.tr.btn_cancel).clicked() {
                                            scan.cancel.store(true, Ordering::Relaxed);
                                        }
                                    },
                                );
                            });
                        });
                }
            });

        if let Some(lang) = new_lang {
            self.set_language(lang);
        }
    }

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        if !self.config.show_sidebar || self.tree.is_none() {
            return;
        }
        let pal = palette(self.config.theme);
        let mut clicked_id: Option<NodeId> = None;
        let mut double_clicked_id: Option<NodeId> = None;

        egui::SidePanel::right("sidebar")
            .resizable(true)
            .default_width(290.0)
            .min_width(220.0)
            .frame(
                Frame::new()
                    .fill(pal.bg_panel)
                    .inner_margin(Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle)),
            )
            .show(ctx, |ui| {
                let Some(tree) = &self.tree else {
                    return;
                };
                let zroot = self.zoom_root.unwrap_or(tree.root);
                let zsize = tree.node(zroot).size(self.config.size_mode).max(1) as f32;

                let showing_search = !self.search_query.trim().is_empty();
                let title = if showing_search {
                    fmt1(
                        &self.tr.sidebar_results,
                        &self.search_match_list.len().to_string(),
                    )
                } else {
                    self.tr.sidebar_largest.clone()
                };
                ui.label(RichText::new(title).strong().size(14.0));
                ui.add_space(6.0);

                let items: Vec<NodeId> = if showing_search {
                    let mut v = self.search_match_list.clone();
                    v.sort_unstable_by(|&a, &b| {
                        tree.node(b)
                            .size(self.config.size_mode)
                            .cmp(&tree.node(a).size(self.config.size_mode))
                    });
                    v
                } else {
                    tree.children(zroot).iter().copied().take(120).collect()
                };

                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for id in items {
                        let node = tree.node(id);
                        if node.is_deleted() {
                            continue;
                        }
                        let sz = node.size(self.config.size_mode);
                        let ratio = (sz as f32 / zsize).clamp(0.0, 1.0);
                        let selected = self.selected_node == Some(id);

                        let desired = Vec2::new(ui.available_width(), 30.0);
                        let (row_rect, resp) = ui.allocate_exact_size(desired, Sense::click());

                        let bg = if selected {
                            pal.accent_soft
                        } else if resp.hovered() {
                            pal.bg_hover
                        } else {
                            pal.bg_card
                        };

                        ui.painter()
                            .rect_filled(row_rect, CornerRadius::same(6), bg);

                        let bar_w = (row_rect.width() * ratio).max(2.0);
                        let bar_rect = EguiRect::from_min_size(
                            Pos2::new(row_rect.min.x, row_rect.max.y - 3.0),
                            Vec2::new(bar_w, 3.0),
                        );
                        ui.painter().rect_filled(
                            bar_rect,
                            CornerRadius::same(2),
                            if node.is_dir() {
                                pal.accent
                            } else {
                                pal.success
                            },
                        );

                        let dot_center =
                            Pos2::new(row_rect.min.x + 12.0, row_rect.center().y - 1.0);
                        ui.painter().circle_filled(
                            dot_center,
                            3.5,
                            if node.is_dir() {
                                pal.accent
                            } else {
                                pal.text_muted
                            },
                        );

                        let size_str = format_bytes(sz);
                        let max_chars = ((row_rect.width() - 96.0) / 6.8).max(8.0) as usize;
                        let name_str = truncate_end(tree.name(id), max_chars);

                        ui.painter().text(
                            Pos2::new(row_rect.min.x + 22.0, row_rect.center().y - 1.0),
                            Align2::LEFT_CENTER,
                            name_str,
                            FontId::proportional(12.5),
                            pal.text_primary,
                        );
                        ui.painter().text(
                            Pos2::new(row_rect.max.x - 8.0, row_rect.center().y - 1.0),
                            Align2::RIGHT_CENTER,
                            size_str,
                            FontId::proportional(11.5),
                            pal.text_muted,
                        );

                        if resp.clicked() {
                            clicked_id = Some(id);
                        }
                        if resp.double_clicked() {
                            double_clicked_id = Some(id);
                        }
                    }
                });
            });

        if let Some(id) = clicked_id {
            self.selected_node = Some(id);
        }
        if let Some(id) = double_clicked_id {
            self.zoom_in(id);
        }
    }

    fn render_status_bar(&mut self, ctx: &egui::Context) {
        let pal = palette(self.config.theme);
        let now = ctx.input(|i| i.time);
        if let Some((_, expires)) = &self.status_toast {
            if now > *expires {
                self.status_toast = None;
            }
        }

        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                Frame::new()
                    .fill(pal.bg_panel)
                    .inner_margin(Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some((msg, _)) = &self.status_toast {
                        ui.label(RichText::new(msg).strong().color(pal.accent).small());
                        return;
                    }

                    if self.hovered_free_space {
                        if let Some(tree) = &self.tree {
                            if let (Some(free), Some(total)) =
                                (tree.free_space_bytes, tree.total_fs_bytes)
                            {
                                let pct = if total > 0 {
                                    format!("{:.1}", (free as f64 / total as f64) * 100.0)
                                } else {
                                    "0.0".to_string()
                                };
                                let txt = fmt3(
                                    &self.tr.status_free_space,
                                    &format_bytes(free),
                                    &format_bytes(total),
                                    &pct,
                                );
                                ui.label(RichText::new(txt).small().color(pal.text_muted));
                            }
                        }
                        return;
                    }

                    let focus_id = self.hovered_node.or(self.selected_node);
                    if let (Some(tree), Some(id)) = (&self.tree, focus_id) {
                        let node = tree.node(id);
                        let path_str = tree.full_path(id).to_string_lossy().into_owned();
                        let zroot = self.zoom_root.unwrap_or(tree.root);
                        let zsize = tree.node(zroot).size(self.config.size_mode).max(1);
                        let pct = format!(
                            "{:.1}",
                            (node.size(self.config.size_mode) as f64 / zsize as f64) * 100.0
                        );

                        ui.label(
                            RichText::new(truncate_middle(&path_str, 90))
                                .small()
                                .color(pal.text_muted),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let info = fmt5(
                                &self.tr.status_item_info,
                                &format_bytes(node.allocated_size),
                                &format_bytes(node.apparent_size),
                                &pct,
                                &format_count(node.file_count as u64),
                                &self.tr.format_age(node.mtime_secs),
                            );
                            ui.label(RichText::new(info).small().color(pal.text_muted));
                        });
                    } else {
                        ui.label(
                            RichText::new(&self.tr.status_ready)
                                .small()
                                .color(pal.text_muted),
                        );
                    }
                });
            });
    }

    fn render_welcome(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = palette(self.config.theme);
        let mut scan_target: Option<PathBuf> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            let max_w = 880.0_f32.min(ui.available_width() - 48.0).max(320.0);
            let side_pad = ((ui.available_width() - max_w) * 0.5).max(16.0);

            ui.add_space(36.0);
            ui.horizontal(|ui| {
                ui.add_space(side_pad);
                ui.vertical(|ui| {
                    ui.set_width(max_w);

                    // Hero card
                    Frame::new()
                        .fill(pal.bg_card)
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(28))
                        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                Frame::new()
                                    .fill(pal.accent_soft)
                                    .corner_radius(CornerRadius::same(20))
                                    .inner_margin(Margin::symmetric(12, 4))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(&self.tr.app_subtitle)
                                                .small()
                                                .strong()
                                                .color(pal.accent),
                                        );
                                    });

                                ui.add_space(10.0);
                                ui.label(RichText::new("SpaceFinder").size(32.0).strong());
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(&self.tr.welcome_tagline)
                                        .color(pal.text_muted)
                                        .size(14.0),
                                );
                                ui.add_space(20.0);

                                ui.horizontal(|ui| {
                                    let btn_row_w = 400.0;
                                    ui.add_space(
                                        ((ui.available_width() - btn_row_w) * 0.5).max(0.0),
                                    );

                                    let primary = egui::Button::new(
                                        RichText::new(&self.tr.btn_open_folder)
                                            .color(Color32::WHITE)
                                            .strong(),
                                    )
                                    .fill(pal.accent)
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(Vec2::new(190.0, 38.0));
                                    if ui.add(primary).clicked() {
                                        self.open_folder_dialog(ctx);
                                    }

                                    ui.add_space(12.0);

                                    if let Ok(home) = std::env::var("HOME") {
                                        let secondary = egui::Button::new(
                                            RichText::new(&self.tr.btn_scan_home).strong(),
                                        )
                                        .fill(pal.bg_elevated)
                                        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                                        .corner_radius(CornerRadius::same(8))
                                        .min_size(Vec2::new(190.0, 38.0));
                                        if ui.add(secondary).clicked() {
                                            scan_target = Some(PathBuf::from(home));
                                        }
                                    }
                                });
                            });
                        });

                    ui.add_space(28.0);
                    ui.label(
                        RichText::new(&self.tr.mounted_volumes)
                            .strong()
                            .size(16.0),
                    );
                    ui.add_space(10.0);

                    // 2-column responsive grid of modern volume cards
                    let cols = if max_w >= 640.0 { 2 } else { 1 };
                    let card_w = (max_w - (cols as f32 - 1.0) * 14.0) / cols as f32;

                    for chunk in self.volumes.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;
                            for vol in chunk {
                                let ratio = vol.used_ratio().clamp(0.0, 1.0);
                                let bar_col = if ratio > 0.88 {
                                    pal.danger
                                } else if ratio > 0.72 {
                                    pal.warning
                                } else {
                                    pal.success
                                };

                                Frame::new()
                                    .fill(pal.bg_card)
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::same(16))
                                    .stroke(Stroke::new(1.0_f32, pal.border_subtle))
                                    .show(ui, |ui| {
                                        ui.set_width(card_w - 34.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(vol.mount_point.display().to_string())
                                                    .strong()
                                                    .size(15.0),
                                            );
                                            Frame::new()
                                                .fill(pal.bg_elevated)
                                                .corner_radius(CornerRadius::same(5))
                                                .inner_margin(Margin::symmetric(6, 2))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(&vol.fs_type)
                                                            .small()
                                                            .color(pal.text_muted),
                                                    );
                                                });
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let scan_btn = egui::Button::new(
                                                        RichText::new(&self.tr.btn_scan)
                                                            .small()
                                                            .strong(),
                                                    )
                                                    .corner_radius(CornerRadius::same(6));
                                                    if ui.add(scan_btn).clicked() {
                                                        scan_target = Some(vol.mount_point.clone());
                                                    }
                                                },
                                            );
                                        });

                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(&vol.device)
                                                .small()
                                                .color(pal.text_muted),
                                        );

                                        ui.add_space(10.0);

                                        let (bar_bg, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 8.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            bar_bg,
                                            CornerRadius::same(4),
                                            pal.bg_elevated,
                                        );
                                        let fill_w = (bar_bg.width() * ratio).max(4.0);
                                        let bar_fg = EguiRect::from_min_size(
                                            bar_bg.min,
                                            Vec2::new(fill_w, bar_bg.height()),
                                        );
                                        ui.painter().rect_filled(
                                            bar_fg,
                                            CornerRadius::same(4),
                                            bar_col,
                                        );

                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} / {}",
                                                    format_bytes(vol.used_bytes()),
                                                    format_bytes(vol.total_bytes)
                                                ))
                                                .small(),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let free_txt = fmt2(
                                                        &self.tr.volume_free_pct,
                                                        &format_bytes(vol.free_bytes),
                                                        &format!("{:.0}", (1.0 - ratio) * 100.0),
                                                    );
                                                    ui.label(
                                                        RichText::new(free_txt)
                                                            .small()
                                                            .color(pal.text_muted),
                                                    );
                                                },
                                            );
                                        });
                                    });
                            }
                        });
                        ui.add_space(14.0);
                    }
                });
            });
            ui.add_space(24.0);
        });

        if let Some(path) = scan_target {
            self.start_full_scan(path, ctx);
        }
    }

    fn render_treemap(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = palette(self.config.theme);
        let outer = ui.available_rect_before_wrap();
        let padded = outer.shrink(6.0);
        let (canvas_rect, response) = ui.allocate_exact_size(outer.size(), Sense::click());
        let draw_rect = padded.intersect(canvas_rect);

        // Recompute layout only when dirty or resized.
        let resized = (draw_rect.size() - self.cached_canvas_size).length_sq() > 0.25;
        if self.layout_dirty || resized {
            if let (Some(tree), Some(zroot)) = (&self.tree, self.zoom_root) {
                let cfg = LayoutConfig {
                    size_mode: self.config.size_mode,
                    show_free_space: self.config.show_free_space,
                    ..Default::default()
                };
                self.cached_layout = compute_treemap(
                    tree,
                    zroot,
                    Rect::new(0.0, 0.0, draw_rect.width(), draw_rect.height()),
                    &cfg,
                );
                self.cached_canvas_size = draw_rect.size();
                self.layout_dirty = false;
            }
        }

        // Hit test under pointer
        self.hovered_node = None;
        self.hovered_free_space = false;
        self.hover_pos = response.hover_pos();
        if let Some(pos) = self.hover_pos {
            let rel_x = pos.x - draw_rect.min.x;
            let rel_y = pos.y - draw_rect.min.y;
            if let Some(hit) = hit_test(&self.cached_layout, rel_x, rel_y) {
                if hit.is_free_space {
                    self.hovered_free_space = true;
                } else {
                    self.hovered_node = hit.node_id;
                }
            }
        }

        // Click / Double-click interactions
        if response.clicked() {
            if let Some(hid) = self.hovered_node {
                self.selected_node = Some(hid);
            }
        }
        if response.double_clicked() {
            if let Some(hid) = self.hovered_node {
                let is_dir = self
                    .tree
                    .as_ref()
                    .map(|t| t.node(hid).is_dir())
                    .unwrap_or(false);
                if is_dir {
                    self.zoom_in(hid);
                } else if let Some(tree) = &self.tree {
                    let path = tree.full_path(hid);
                    let _ = open_path(&path);
                }
            }
        }

        if response.secondary_clicked() {
            self.context_target = self.hovered_node;
            if let Some(hid) = self.hovered_node {
                self.selected_node = Some(hid);
            }
        }

        // Paint treemap
        let painter = ui.painter_at(canvas_rect);
        painter.rect_filled(canvas_rect, 0.0, pal.bg_canvas);

        let origin = draw_rect.min;
        let has_search = !self.search_matches.is_empty();
        let mut hovered_rect_egui: Option<EguiRect> = None;

        if let Some(tree) = &self.tree {
            for lr in &self.cached_layout {
                let er = EguiRect::from_min_size(
                    Pos2::new(origin.x + lr.rect.x, origin.y + lr.rect.y),
                    Vec2::new(lr.rect.w, lr.rect.h),
                );
                let radius = if lr.is_dir && lr.rect.w > 24.0 && lr.rect.h > 24.0 {
                    CornerRadius::same(4)
                } else if lr.rect.w > 12.0 && lr.rect.h > 12.0 {
                    CornerRadius::same(2)
                } else {
                    CornerRadius::ZERO
                };

                let fill = fill_color_for_rect(tree, lr, self.config.color_mode, self.config.theme);
                let is_hovered = !lr.is_free_space && lr.node_id == self.hovered_node;
                let is_selected = !lr.is_free_space && lr.node_id == self.selected_node;
                let is_match = is_node_in_set(lr.node_id, &self.search_matches);

                if is_hovered {
                    hovered_rect_egui = Some(er);
                }

                painter.rect_filled(er, radius, fill);

                // Subtle top inner glass highlight for tactile modern depth
                if !lr.is_dir && lr.rect.h >= 12.0 && lr.rect.w >= 12.0 {
                    let hl_alpha = if self.config.theme == ThemeMode::Dark {
                        26
                    } else {
                        90
                    };
                    painter.line_segment(
                        [
                            Pos2::new(er.min.x + 2.0, er.min.y + 1.0),
                            Pos2::new(er.max.x - 2.0, er.min.y + 1.0),
                        ],
                        Stroke::new(1.0_f32, Color32::from_white_alpha(hl_alpha)),
                    );
                }

                // Hatched free space tile
                if lr.is_free_space {
                    let tile_painter = ui.painter_at(er);
                    let hatch_col = if self.config.theme == ThemeMode::Dark {
                        Color32::from_white_alpha(12)
                    } else {
                        Color32::from_black_alpha(14)
                    };
                    let step = 14.0_f32;
                    let span = er.width() + er.height();
                    let mut d = -er.height();
                    while d < span {
                        tile_painter.line_segment(
                            [
                                Pos2::new(er.min.x + d, er.max.y),
                                Pos2::new(er.min.x + d + er.height(), er.min.y),
                            ],
                            Stroke::new(1.0_f32, hatch_col),
                        );
                        d += step;
                    }

                    if lr.rect.w > 72.0 && lr.rect.h > 30.0 {
                        let label = format!("{}\n{}", self.tr.free_space, format_bytes(lr.size));
                        painter.text(
                            er.center(),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(12.0),
                            text_color_for_bg(fill),
                        );
                    }
                } else if let Some(hr) = lr.header_rect {
                    // Modern directory header strip
                    let ehr = EguiRect::from_min_size(
                        Pos2::new(origin.x + hr.x, origin.y + hr.y),
                        Vec2::new(hr.w, hr.h),
                    );
                    let hfill = header_color_for_dir(fill, self.config.theme);
                    painter.rect_filled(
                        ehr,
                        CornerRadius {
                            nw: 3,
                            ne: 3,
                            sw: 0,
                            se: 0,
                        },
                        hfill,
                    );

                    if let Some(nid) = lr.node_id {
                        let name = tree.name(nid);
                        let title = if hr.w > 140.0 {
                            format!("{name}  •  {}", format_bytes(lr.size))
                        } else {
                            name.to_string()
                        };
                        let max_chars = ((hr.w - 10.0) / 6.6).max(1.0) as usize;
                        let clipped = truncate_end(&title, max_chars);
                        painter.text(
                            Pos2::new(ehr.min.x + 6.0, ehr.center().y),
                            Align2::LEFT_CENTER,
                            clipped,
                            FontId::proportional(11.5),
                            text_color_for_bg(hfill),
                        );
                    }
                } else if !lr.is_dir && lr.rect.w > 38.0 && lr.rect.h > 18.0 {
                    if let Some(nid) = lr.node_id {
                        let name = tree.name(nid);
                        let max_chars = ((lr.rect.w - 10.0) / 6.5).max(2.0) as usize;
                        let line1 = truncate_end(name, max_chars);
                        if lr.rect.h > 34.0 && lr.rect.w > 58.0 {
                            painter.text(
                                Pos2::new(er.center().x, er.center().y - 6.5),
                                Align2::CENTER_CENTER,
                                line1,
                                FontId::proportional(11.5),
                                text_color_for_bg(fill),
                            );
                            painter.text(
                                Pos2::new(er.center().x, er.center().y + 7.5),
                                Align2::CENTER_CENTER,
                                format_bytes(lr.size),
                                FontId::proportional(10.5),
                                muted_text_color_for_bg(fill),
                            );
                        } else {
                            painter.text(
                                er.center(),
                                Align2::CENTER_CENTER,
                                line1,
                                FontId::proportional(11.0),
                                text_color_for_bg(fill),
                            );
                        }
                    }
                }

                if has_search && !is_match && !lr.is_dir {
                    painter.rect_filled(er, radius, Color32::from_black_alpha(135));
                }

                painter.rect_stroke(
                    er,
                    radius,
                    Stroke::new(1.0_f32, pal.border_tile),
                    StrokeKind::Inside,
                );

                if is_match {
                    painter.rect_stroke(
                        er,
                        radius,
                        Stroke::new(2.0_f32, Color32::from_rgb(250, 204, 21)),
                        StrokeKind::Inside,
                    );
                }

                if is_selected {
                    painter.rect_stroke(
                        er,
                        radius,
                        Stroke::new(2.0_f32, pal.accent),
                        StrokeKind::Inside,
                    );
                }
            }

            if let Some(her) = hovered_rect_egui {
                painter.rect_stroke(
                    her,
                    CornerRadius::same(3),
                    Stroke::new(2.0_f32, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }

            // Floating modern hover HUD card
            if let (Some(hid), Some(pos)) = (self.hovered_node, self.hover_pos) {
                if self.delete_prompt.is_none() {
                    let node = tree.node(hid);
                    let zroot = self.zoom_root.unwrap_or(tree.root);
                    let zsize = tree.node(zroot).size(self.config.size_mode).max(1);
                    let size = node.size(self.config.size_mode);
                    let pct = (size as f64 / zsize as f64) * 100.0;

                    let card_size = Vec2::new(250.0, 74.0);
                    let mut card_pos = pos + Vec2::new(16.0, 18.0);
                    if card_pos.x + card_size.x > draw_rect.max.x {
                        card_pos.x = (pos.x - card_size.x - 14.0).max(draw_rect.min.x);
                    }
                    if card_pos.y + card_size.y > draw_rect.max.y {
                        card_pos.y = (pos.y - card_size.y - 14.0).max(draw_rect.min.y);
                    }

                    let card_rect = EguiRect::from_min_size(card_pos, card_size);
                    let hud_bg = if self.config.theme == ThemeMode::Dark {
                        Color32::from_rgba_unmultiplied(17, 20, 28, 240)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 245)
                    };

                    painter.rect_filled(card_rect, CornerRadius::same(9), hud_bg);
                    painter.rect_stroke(
                        card_rect,
                        CornerRadius::same(9),
                        Stroke::new(1.0_f32, pal.border_subtle),
                        StrokeKind::Inside,
                    );

                    let name = truncate_end(tree.name(hid), 30);
                    painter.text(
                        Pos2::new(card_rect.min.x + 12.0, card_rect.min.y + 18.0),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(13.0),
                        pal.text_primary,
                    );

                    painter.text(
                        Pos2::new(card_rect.min.x + 12.0, card_rect.min.y + 38.0),
                        Align2::LEFT_CENTER,
                        format!("{}  ({:.1}%)", format_bytes(size), pct),
                        FontId::proportional(12.0),
                        pal.accent,
                    );

                    let age_str = self.tr.format_age(node.mtime_secs);
                    let meta_str = if node.is_dir() {
                        fmt2(
                            &self.tr.hud_dir_meta,
                            &format_count(node.file_count as u64),
                            &age_str,
                        )
                    } else {
                        age_str
                    };
                    painter.text(
                        Pos2::new(card_rect.min.x + 12.0, card_rect.min.y + 56.0),
                        Align2::LEFT_CENTER,
                        meta_str,
                        FontId::proportional(11.0),
                        pal.text_muted,
                    );

                    let bar_w = ((card_rect.width() - 24.0) * (pct as f32 / 100.0))
                        .clamp(3.0, card_rect.width() - 24.0);
                    let bar_r = EguiRect::from_min_size(
                        Pos2::new(card_rect.min.x + 12.0, card_rect.max.y - 6.0),
                        Vec2::new(bar_w, 2.5),
                    );
                    painter.rect_filled(bar_r, CornerRadius::same(2), pal.accent);
                }
            }
        }

        // Right-click context menu
        let mut pending_action: Option<ContextAction> = None;
        response.context_menu(|ui| {
            let Some(target_id) = self.context_target else {
                ui.label(&self.tr.ctx_none);
                return;
            };
            let Some(tree) = &self.tree else {
                return;
            };
            let node = tree.node(target_id);
            ui.label(RichText::new(tree.name(target_id)).strong());
            ui.label(
                RichText::new(format_bytes(node.size(self.config.size_mode)))
                    .small()
                    .color(pal.text_muted),
            );
            ui.separator();

            if node.is_dir() && ui.button(&self.tr.ctx_zoom_in).clicked() {
                pending_action = Some(ContextAction::ZoomIn(target_id));
                ui.close_menu();
            }
            if ui.button(&self.tr.ctx_open).clicked() {
                pending_action = Some(ContextAction::Open(target_id));
                ui.close_menu();
            }
            if ui.button(&self.tr.ctx_reveal).clicked() {
                pending_action = Some(ContextAction::Reveal(target_id));
                ui.close_menu();
            }
            if ui.button(&self.tr.ctx_terminal).clicked() {
                pending_action = Some(ContextAction::Terminal(target_id));
                ui.close_menu();
            }
            if ui.button(&self.tr.ctx_copy_path).clicked() {
                pending_action = Some(ContextAction::CopyPath(target_id));
                ui.close_menu();
            }
            if node.is_dir() && ui.button(&self.tr.ctx_rescan).clicked() {
                pending_action = Some(ContextAction::Rescan(target_id));
                ui.close_menu();
            }

            if target_id != tree.root {
                ui.separator();
                if ui.button(&self.tr.ctx_trash).clicked() {
                    pending_action = Some(ContextAction::Trash(target_id));
                    ui.close_menu();
                }
                if ui
                    .button(RichText::new(&self.tr.ctx_delete_permanent).color(pal.danger))
                    .clicked()
                {
                    pending_action = Some(ContextAction::DeletePermanent(target_id));
                    ui.close_menu();
                }
            }
        });

        if let Some(action) = pending_action {
            self.apply_context_action(action, ctx);
        }
    }

    fn apply_context_action(&mut self, action: ContextAction, ctx: &egui::Context) {
        let Some(tree) = &self.tree else {
            return;
        };
        match action {
            ContextAction::ZoomIn(id) => self.zoom_in(id),
            ContextAction::Open(id) => {
                let path = tree.full_path(id);
                if let Err(e) = open_path(&path) {
                    let msg = fmt1(&self.tr.toast_error, &e.to_string());
                    self.set_toast(ctx, msg);
                }
            }
            ContextAction::Reveal(id) => {
                let path = tree.full_path(id);
                if let Err(e) = reveal_in_file_manager(&path) {
                    let msg = fmt1(&self.tr.toast_error, &e.to_string());
                    self.set_toast(ctx, msg);
                }
            }
            ContextAction::Terminal(id) => {
                let path = tree.full_path(id);
                if let Err(e) = open_terminal_at(&path) {
                    let msg = fmt1(&self.tr.toast_error, &e.to_string());
                    self.set_toast(ctx, msg);
                }
            }
            ContextAction::CopyPath(id) => {
                let path = tree.full_path(id).to_string_lossy().into_owned();
                ctx.copy_text(path);
                let msg = self.tr.toast_path_copied.clone();
                self.set_toast(ctx, msg);
            }
            ContextAction::Rescan(id) => self.start_subtree_rescan(id, ctx),
            ContextAction::Trash(id) => self.request_delete(id, false),
            ContextAction::DeletePermanent(id) => self.request_delete(id, true),
        }
    }

    fn render_delete_modal(&mut self, ctx: &egui::Context) {
        let Some(prompt) = self.delete_prompt.clone() else {
            return;
        };
        let pal = palette(self.config.theme);

        let mut confirm = false;
        let mut cancel = false;

        let title = if prompt.permanent {
            self.tr.modal_delete_title.as_str()
        } else {
            self.tr.modal_trash_title.as_str()
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(400.0);
                if prompt.permanent {
                    ui.label(RichText::new(&self.tr.modal_delete_warning).color(pal.danger));
                } else {
                    ui.label(&self.tr.modal_trash_prompt);
                }
                ui.add_space(8.0);
                Frame::new()
                    .fill(pal.bg_canvas)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.monospace(prompt.path.display().to_string());
                    });
                ui.add_space(4.0);
                let sz_txt = fmt1(&self.tr.modal_size, &format_bytes(prompt.size));
                ui.label(RichText::new(sz_txt).small().color(pal.text_muted));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ui.button(&self.tr.btn_cancel).clicked() {
                        cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn = if prompt.permanent {
                            egui::Button::new(
                                RichText::new(&self.tr.modal_confirm_delete).color(Color32::WHITE),
                            )
                            .fill(pal.danger)
                        } else {
                            egui::Button::new(
                                RichText::new(&self.tr.modal_confirm_trash).color(Color32::WHITE),
                            )
                            .fill(pal.accent)
                        };
                        if ui.add(btn).clicked() {
                            confirm = true;
                        }
                    });
                });
            });

        if cancel {
            self.delete_prompt = None;
        } else if confirm {
            self.delete_prompt = None;
            self.execute_delete(prompt, ctx);
        }
    }
}

enum ContextAction {
    ZoomIn(NodeId),
    Open(NodeId),
    Reveal(NodeId),
    Terminal(NodeId),
    CopyPath(NodeId),
    Rescan(NodeId),
    Trash(NodeId),
    DeletePermanent(NodeId),
}

impl eframe::App for SpaceFinderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_active_scan(ctx);
        self.handle_shortcuts(ctx);

        self.render_header(ctx);
        self.render_status_bar(ctx);
        self.render_sidebar(ctx);

        let pal = palette(self.config.theme);
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(pal.bg_canvas))
            .show(ctx, |ui| {
                if self.tree.is_some() {
                    self.render_treemap(ui, ctx);
                } else {
                    self.render_welcome(ui, ctx);
                }
            });

        self.render_delete_modal(ctx);
    }
}

fn icon_refresh_button(ui: &mut egui::Ui, enabled: bool, color: Color32) -> egui::Response {
    let size = Vec2::splat(28.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let visuals = ui.style().interact(&resp);
    let bg = if !enabled {
        ui.style().visuals.widgets.inactive.bg_fill
    } else if resp.is_pointer_button_down_on() || resp.hovered() {
        visuals.bg_fill
    } else {
        ui.style().visuals.widgets.inactive.bg_fill
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
    if enabled && resp.hovered() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(7),
            visuals.bg_stroke,
            StrokeKind::Inside,
        );
    }

    let stroke_col = if enabled {
        color
    } else {
        color.gamma_multiply(0.4)
    };
    let center = rect.center();
    let r = 6.2_f32;
    let segments = 20;
    let start_angle = -0.35_f32;
    let end_angle = std::f32::consts::TAU - 1.15_f32;
    let mut pts = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let a = start_angle + t * (end_angle - start_angle);
        pts.push(Pos2::new(center.x + r * a.cos(), center.y + r * a.sin()));
    }
    let stroke = Stroke::new(1.7_f32, stroke_col);
    ui.painter().add(egui::Shape::line(pts, stroke));

    let tip = Pos2::new(
        center.x + r * start_angle.cos(),
        center.y + r * start_angle.sin(),
    );
    ui.painter()
        .line_segment([tip, Pos2::new(tip.x - 4.2, tip.y - 0.6)], stroke);
    ui.painter()
        .line_segment([tip, Pos2::new(tip.x + 0.5, tip.y - 4.2)], stroke);

    resp
}

fn truncate_end(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 5 {
        return truncate_end(s, max_chars);
    }
    let keep = (max_chars - 1) / 2;
    let start: String = s.chars().take(keep).collect();
    let end: String = s.chars().skip(count - keep).collect();
    format!("{start}…{end}")
}
