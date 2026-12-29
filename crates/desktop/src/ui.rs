//! egui user interface: the Desk canvas, device panel with quick modes,
//! viewer tabs, pairing and consent dialogs.

use std::{collections::HashMap, sync::Arc, time::Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, Vec2};
use txu_core::{AudioSource, Caps, Consent, DeviceKind, DisplayMode, Edge, InputEvent, LocalInfo, MouseButton, PeerStatus, Role};

use egui_phosphor::regular as ic;

use crate::{
    engine::{Engine, PromptKind},
    keys,
};

// Palette: neutral greyish-black, no colour tint. One soft light accent.
const BG: Color32 = Color32::from_rgb(17, 17, 17);
const PANEL: Color32 = Color32::from_rgb(24, 24, 24);
const CARD: Color32 = Color32::from_rgb(46, 46, 46);
const CARD_OFF: Color32 = Color32::from_rgb(30, 30, 30);
const GOLD: Color32 = Color32::from_rgb(226, 226, 226);
const CYAN: Color32 = Color32::from_rgb(200, 200, 200);
const MUTED: Color32 = Color32::from_rgb(140, 140, 140);
const TILE: Color32 = Color32::from_rgb(31, 31, 31);
const TILE_HOVER: Color32 = Color32::from_rgb(38, 38, 38);
const LOCAL: Color32 = Color32::from_rgb(70, 70, 70);

#[derive(PartialEq, Clone)]
enum Page {
    Devices,
    Arrange,
    Viewer(String),
}

pub struct App {
    engine: Arc<Engine>,
    page: Page,
    selected: Option<String>,
    drag: Option<(String, Vec2)>,
    drag_pos: HashMap<String, Pos2>,
    zoom: f32,
    pair_open: bool,
    pair_code: Option<String>,
    pair_qr: Option<TextureHandle>,
    pair_addr: String,
    pair_digits: [String; 6],
    pair_tab: u8,
    pair_since: Option<Instant>,
    pair_started: bool,
    settings_open: bool,
    name_edit: String,
    textures: HashMap<String, TextureHandle>,
    info_sent: Option<(u32, u32)>,
    viewer_mods: egui::Modifiers,
    last_abs: Option<(f32, f32)>,
    fullscreen: bool,
    started: Instant,
    shot_requested: bool,
    logo: Option<TextureHandle>,
    xmark: Option<TextureHandle>,
    editing_name: bool,
    name_focus_set: bool,
    minimized_once: bool,
    has_virtual_display: bool,
    modes: Vec<DisplayMode>,
    mic_ready: bool,
    vd_installing: bool,
    vd_done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    missing_deps: Vec<String>,
    deps_installing: bool,
    deps_done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    mic_installing: bool,
    mic_install_done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    opened_casts: std::collections::HashSet<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, engine: Arc<Engine>) -> Self {
        engine.set_ctx(cc.egui_ctx.clone());
        style(&cc.egui_ctx);
        let name = engine.node.name();
        Self {
            engine,
            page: Page::Devices,
            selected: None,
            drag: None,
            drag_pos: HashMap::new(),
            zoom: 1.0,
            pair_open: false,
            pair_code: None,
            pair_qr: None,
            pair_addr: String::new(),
            pair_digits: Default::default(),
            pair_tab: 0,
            pair_since: None,
            pair_started: false,
            settings_open: false,
            name_edit: name,
            textures: HashMap::new(),
            info_sent: None,
            viewer_mods: Default::default(),
            last_abs: None,
            fullscreen: false,
            started: Instant::now(),
            shot_requested: false,
            logo: image::load_from_memory(include_bytes!("../../../assets/icon-256.png")).ok().map(|i| {
                let i = i.to_rgba8();
                cc.egui_ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i), egui::TextureOptions::LINEAR)
            }),
            minimized_once: false,
            editing_name: false,
            name_focus_set: false,
            xmark: image::load_from_memory(include_bytes!("../../../assets/x-mark.png")).ok().map(|i| {
                let i = i.to_rgba8();
                cc.egui_ctx.load_texture("xmark", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i), egui::TextureOptions::LINEAR)
            }),
            has_virtual_display: crate::platform::has_virtual_display(),
            modes: display_modes(),
            mic_ready: crate::platform::audio::virtual_mic_ready(),
            vd_installing: false,
            vd_done: Default::default(),
            missing_deps: crate::platform::missing_dependencies(),
            deps_installing: false,
            deps_done: Default::default(),
            mic_installing: false,
            mic_install_done: Default::default(),
            opened_casts: Default::default(),
        }
    }

    /// TXU_SCREENSHOT=path.png saves a screenshot of the window after a few seconds
    /// (TXU_SCREENSHOT_SELECT selects the first paired device, TXU_SCREENSHOT_PAGE=pair opens pairing,
    /// TXU_SCREENSHOT_VIEW=first opens the first viewer tab).
    fn debug_screenshot(&mut self, ctx: &egui::Context) {
        let Ok(path) = std::env::var("TXU_SCREENSHOT") else { return };
        let delay = std::env::var("TXU_SCREENSHOT_DELAY").ok().and_then(|d| d.parse().ok()).unwrap_or(4.0);
        let t = self.started.elapsed().as_secs_f32();
        if t > delay - 1.0 && t < delay {
            if std::env::var("TXU_SCREENSHOT_SELECT").is_ok() && self.selected.is_none() {
                self.selected = self.engine.state.lock().peers.first().map(|p| p.id.clone());
            }
            if std::env::var("TXU_SCREENSHOT_PAGE").as_deref() == Ok("pair") && !self.pair_open {
                self.pair_open = true;
            }
            if std::env::var("TXU_SCREENSHOT_VIEW").is_ok() && self.page != Page::Arrange {
                if let Some(p) = self.engine.state.lock().viewers.keys().next().cloned() {
                    self.page = Page::Viewer(p);
                }
            }
        }
        if t > delay && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let shot = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let Some(img) = shot {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                let _ = buf.save(&path);
                log::info!("screenshot saved to {path}");
            }
        }
        if t < delay + 3.0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn report_screen(&mut self, ctx: &egui::Context) {
        let (size, ppp) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().native_pixels_per_point.unwrap_or(1.0)));
        let Some(size) = size else { return };
        let px = ((size.x * ppp) as u32, (size.y * ppp) as u32);
        if self.info_sent == Some(px) || px.0 < 100 {
            return;
        }
        self.info_sent = Some(px);
        self.engine.node.set_local_info(local_info(px.0, px.1, ppp));
        // Keep this device's card the size of its screen (logical units), unless the
        // keyboard/mouse capture already reported the exact desktop size.
        if self.engine.state.lock().capture_bounds {
            return;
        }
        let me = self.engine.node.id();
        let (w, h) = (size.x, size.y);
        self.engine.node.update_desk(|d| match d.card_mut(&me) {
            Some(c) if (c.w - w).abs() > 1.0 || (c.h - h).abs() > 1.0 => {
                c.w = w;
                c.h = h;
                true
            }
            _ => false,
        });
    }
}

/// Ways this PC can show its screen on another device.
pub fn display_modes() -> Vec<DisplayMode> {
    let mut m = vec![];
    if crate::platform::has_virtual_display() {
        m.push(DisplayMode::Extend);
        if crate::platform::displays::can_only_other() {
            m.push(DisplayMode::Only);
        }
    }
    m.push(DisplayMode::Duplicate);
    m
}

pub fn local_info(w: u32, h: u32, density: f32) -> LocalInfo {
    LocalInfo {
        w,
        h,
        density,
        caps: Caps {
            screen: true,
            control: true,
            kvm_source: true,
            clipboard: true,
            files: true,
            audio_out: vec![AudioSource::System, AudioSource::Mic],
            audio_play: true,
            virtual_mic: cfg!(target_os = "linux"),
            virtual_display: crate::platform::has_virtual_display(),
            display_modes: display_modes(),
        },
    }
}

fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    let mut v = egui::Visuals::dark();
    v.widgets.inactive.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.active.corner_radius = CornerRadius::same(8);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(8);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(18));
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.selection.bg_fill = CARD;
    v.widgets.hovered.bg_fill = TILE_HOVER;
    v.widgets.inactive.bg_fill = TILE;
    v.widgets.inactive.weak_bg_fill = TILE;
    v.widgets.active.bg_fill = CARD;
    v.window_corner_radius = CornerRadius::same(10);
    ctx.set_visuals(v);
    let mut s = (*ctx.style()).clone();
    s.spacing.item_spacing = Vec2::new(8.0, 7.0);
    s.spacing.button_padding = Vec2::new(12.0, 6.0);
    use egui::{FontFamily, TextStyle};
    s.text_styles = [
        (TextStyle::Heading, FontId::new(22.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    ctx.set_style(s);
}

fn kind_icon(k: DeviceKind) -> &'static str {
    match k {
        DeviceKind::Linux => ic::LINUX_LOGO,
        DeviceKind::Windows => ic::WINDOWS_LOGO,
        DeviceKind::Android => ic::DEVICE_TABLET,
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.report_screen(ctx);
        self.debug_screenshot(ctx);
        if self.vd_done.swap(false, std::sync::atomic::Ordering::AcqRel) {
            self.vd_installing = false;
            self.has_virtual_display = crate::platform::has_virtual_display();
            self.modes = display_modes();
            self.info_sent = None; // tell the other devices about the new modes
        }
        if self.deps_done.swap(false, std::sync::atomic::Ordering::AcqRel) {
            self.deps_installing = false;
            self.missing_deps = crate::platform::missing_dependencies();
        }
        if !self.missing_deps.is_empty() && !self.fullscreen {
            egui::TopBottomPanel::top("deps").frame(egui::Frame::new().fill(Color32::from_rgb(60, 45, 20)).inner_margin(egui::Margin::symmetric(14, 8))).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}  Sound features need: {}", ic::WARNING_CIRCLE, self.missing_deps.join(", "))).color(Color32::WHITE));
                    let label = if self.deps_installing { "Installing…" } else { "Install (one click)" };
                    if ui.add_enabled(!self.deps_installing, egui::Button::new(label)).clicked() {
                        self.deps_installing = true;
                        let engine = self.engine.clone();
                        let flag = self.deps_done.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = crate::platform::install_dependencies() {
                                engine.toast(format!("{e:#}"));
                            }
                            flag.store(true, std::sync::atomic::Ordering::Release);
                        });
                    }
                });
            });
        }
        if self.mic_install_done.swap(false, std::sync::atomic::Ordering::AcqRel) {
            self.mic_installing = false;
            self.mic_ready = crate::platform::audio::virtual_mic_ready();
        }
        // A device started showing its screen here: open it.
        let cast_in: Vec<String> = self.engine.state.lock().viewers.iter().filter(|(_, v)| v.by_role).map(|(k, _)| k.clone()).collect();
        for p in &cast_in {
            if !self.opened_casts.contains(p) {
                self.opened_casts.insert(p.clone());
                self.page = Page::Viewer(p.clone());
            }
        }
        self.opened_casts.retain(|p| cast_in.contains(p));
        if !self.minimized_once {
            self.minimized_once = true;
            if std::env::args().any(|a| a == "--minimized") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        }
        if self.started.elapsed().as_secs() < 2 {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if !self.fullscreen {
            self.top_bar(ctx);
            self.bottom_bar(ctx);
            self.device_list(ctx);
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(ctx, |ui| match self.page.clone() {
            Page::Devices => self.device_page(ui),
            Page::Arrange => self.desk(ui),
            Page::Viewer(p) => self.viewer(ui, &p),
        });
        self.pair_dialog(ctx);
        self.settings_dialog(ctx);
        self.prompt_dialog(ctx);
        self.display_dialog(ctx);
    }
}

impl App {
    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top").frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(14, 10))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                // Wordmark on a white pill: "Trini" + the Trinix X mark + " Ultra".
                egui::Frame::new().fill(Color32::WHITE).corner_radius(10).inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label(RichText::new("Trini").size(21.0).strong().color(Color32::from_rgb(22, 22, 22)));
                        if let Some(x) = &self.xmark {
                            ui.add_space(1.0);
                            ui.image((x.id(), Vec2::splat(18.0)));
                        }
                        ui.label(RichText::new(" Ultra").size(21.0).color(Color32::from_rgb(80, 80, 80)));
                    });
                });
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add_space(14.0);
                let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 26.0), Sense::hover());
                ui.painter().rect_filled(sep_rect, CornerRadius::ZERO, Color32::from_white_alpha(40));
                ui.add_space(10.0);
                // This device, as a small chip.
                egui::Frame::new().fill(TILE).corner_radius(14).inner_margin(egui::Margin::symmetric(12, 5)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(kind_icon(self.engine.node.kind())).size(15.0).color(Color32::WHITE));
                        ui.label(RichText::new("This device").size(13.0).color(MUTED));
                        if self.editing_name {
                            let r = ui.add(egui::TextEdit::singleline(&mut self.name_edit).desired_width(170.0).char_limit(48));
                            if !r.has_focus() && !self.name_focus_set {
                                r.request_focus();
                                self.name_focus_set = true;
                            }
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if (ui.small_button(ic::CHECK).on_hover_text("Save").clicked() || enter) && !self.name_edit.trim().is_empty() {
                                let n = self.name_edit.trim().to_string();
                                self.engine.node.set_name(n.clone());
                                crate::save_name(&n);
                                self.editing_name = false;
                            } else if esc || ui.small_button(ic::X).on_hover_text("Cancel").clicked() {
                                self.editing_name = false;
                            }
                        } else {
                            ui.label(RichText::new(self.engine.node.name()).size(14.5).strong().color(Color32::WHITE));
                        }
                    });
                });
                if !self.editing_name {
                    // Just the pencil, outside the chip.
                    let pencil = egui::Button::new(RichText::new(ic::PENCIL_SIMPLE).size(16.0).color(MUTED)).frame(false);
                    if ui.add(pencil).on_hover_text("Rename this device").clicked() {
                        self.name_edit = self.engine.node.name();
                        self.editing_name = true;
                        self.name_focus_set = false;
                    }
                }
                ui.add_space(12.0);
                let state = self.engine.state.lock();
                let kvm = state.kvm_status.clone();
                let tabs: Vec<(String, String)> = state.viewers.keys().map(|k| (k.clone(), name(&state.peers, k))).collect();
                drop(state);
                for (id, n) in tabs {
                    if ui.selectable_label(self.page == Page::Viewer(id.clone()), format!("{}  {n}", ic::MONITOR_PLAY)).clicked() {
                        self.page = Page::Viewer(id);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(RichText::new(ic::GEAR).size(17.0)).on_hover_text("Settings").clicked() {
                        self.settings_open = true;
                    }
                    if !kvm.is_empty() {
                        ui.label(RichText::new(kvm).small().color(MUTED));
                    }
                });
            });
        });
    }

    fn bottom_bar(&mut self, ctx: &egui::Context) {
        let (toasts, transfers, peers) = {
            let s = self.engine.state.lock();
            (s.toasts.iter().map(|t| t.0.clone()).collect::<Vec<_>>(), s.transfers.iter().rev().take(4).cloned().collect::<Vec<_>>(), s.peers.clone())
        };
        if toasts.is_empty() && transfers.is_empty() {
            return;
        }
        egui::TopBottomPanel::bottom("bottom").frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::symmetric(14, 8))).show(ctx, |ui| {
            for t in &transfers {
                ui.horizontal(|ui| {
                    let dir = if t.incoming { ic::DOWNLOAD_SIMPLE } else { ic::UPLOAD_SIMPLE };
                    ui.label(format!("{dir} {} · {}", t.name, name(&peers, &t.peer)));
                    match &t.result {
                        None => {
                            let frac = if t.size == 0 { 1.0 } else { t.done as f32 / t.size as f32 };
                            let secs = t.started.elapsed().as_secs_f32().max(0.1);
                            ui.add(egui::ProgressBar::new(frac).desired_width(180.0).text(format!("{:.1} MB/s", t.done as f32 / secs / 1e6)));
                            if ui.small_button(ic::X).clicked() {
                                self.engine.cancel_transfer(t.id);
                            }
                        }
                        Some(Ok(m)) => {
                            ui.label(RichText::new(format!("{} {}", ic::CHECK_CIRCLE, short_path(m))).color(Color32::LIGHT_GREEN));
                        }
                        Some(Err(e)) => {
                            ui.label(RichText::new(format!("{} {e}", ic::WARNING_CIRCLE)).color(Color32::LIGHT_RED));
                        }
                    }
                });
            }
            for t in toasts {
                ui.label(RichText::new(t).color(GOLD));
            }
        });
    }

    // ---------------------------------------------------------------- desk

    fn desk(&mut self, ui: &mut egui::Ui) {
        let (desk, peers) = {
            let s = self.engine.state.lock();
            (s.desk.clone(), s.peers.clone())
        };
        let me = self.engine.node.id();
        let avail = ui.available_rect_before_wrap();
        let (resp, painter) = ui.allocate_painter(avail.size(), Sense::click());
        if desk.cards.is_empty() {
            return;
        }
        // Fit all cards.
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for c in &desk.cards {
            x0 = x0.min(c.x);
            y0 = y0.min(c.y);
            x1 = x1.max(c.right());
            y1 = y1.max(c.bottom());
        }
        let pad = 80.0;
        let scale = ((avail.width() - pad * 2.0) / (x1 - x0)).min((avail.height() - pad * 2.0) / (y1 - y0)).clamp(0.02, 1.0) * self.zoom;
        let origin = avail.center() - Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0) * scale;
        let to_screen = |x: f32, y: f32| origin + Vec2::new(x, y) * scale;

        painter.text(avail.left_top() + Vec2::new(16.0, 12.0), Align2::LEFT_TOP, "Drag screens to match your desk. Push the pointer across a glowing edge to use that device.", FontId::proportional(13.0), MUTED);

        let online = |id: &str| id == me || peers.iter().any(|p| p.id == id && p.online);
        let mut released: Option<(String, Pos2)> = None;
        for c in &desk.cards {
            let local = c.id == me;
            let pos = self.drag_pos.get(&c.id).copied().unwrap_or_else(|| to_screen(c.x, c.y));
            let rect = Rect::from_min_size(pos, Vec2::new(c.w, c.h) * scale);
            let id = ui.id().with(("card", &c.id));
            let r = ui.interact(rect, id, Sense::click_and_drag());
            if r.drag_started() {
                if let Some(p) = r.interact_pointer_pos() {
                    self.drag = Some((c.id.clone(), p - rect.min));
                }
            }
            if r.dragged() {
                if let (Some((did, off)), Some(p)) = (&self.drag, r.interact_pointer_pos()) {
                    if did == &c.id {
                        self.drag_pos.insert(c.id.clone(), p - *off);
                    }
                }
            }
            if r.drag_stopped() {
                if let Some(p) = self.drag_pos.get(&c.id) {
                    released = Some((c.id.clone(), *p));
                }
                self.drag = None;
            }
            if r.clicked() {
                self.selected = Some(c.id.clone());
            }
            let peer = peers.iter().find(|p| p.id == c.id);
            let is_online = online(&c.id);
            let fill = if local { LOCAL } else if is_online { CARD } else { CARD_OFF };
            let sel = self.selected.as_deref() == Some(&c.id);
            painter.rect(rect, CornerRadius::same(8), fill, Stroke::new(if sel { 3.0_f32 } else { 1.0 }, if sel { Color32::WHITE } else { Color32::from_white_alpha(40) }), StrokeKind::Inside);
            let (title, kind) = if local { (format!("{} (this device)", self.engine.node.name()), self.engine.node.kind()) } else { (peer.map(|p| p.name.clone()).unwrap_or_else(|| "Device".into()), peer.map(|p| p.kind).unwrap_or(DeviceKind::Linux)) };
            let text_color = Color32::WHITE;
            painter.text(rect.center() - Vec2::new(0.0, 10.0), Align2::CENTER_CENTER, format!("{} {}", kind_icon(kind), title), FontId::proportional(14.0), text_color);
            let sub = match c.role {
                Role::Own if local => "Your keyboard & mouse".to_string(),
                Role::Own => if is_online { "Side by side".into() } else { "Offline".into() },
                Role::SecondScreen => format!("Second screen of {}", if c.host == me { "this PC".into() } else { name(&peers, &c.host) }),
                Role::Mirror => format!("Mirrors {}", if c.host == me { "this PC".into() } else { name(&peers, &c.host) }),
            };
            painter.text(rect.center() + Vec2::new(0.0, 10.0), Align2::CENTER_CENTER, sub, FontId::proportional(11.5), text_color.gamma_multiply(0.8));
        }
        // Live shared edges of this device.
        for (edge, a, b, _) in desk.shared_edges(&me, &|id| online(id) && id != me) {
            if let Some(c) = desk.card(&me) {
                let r = Rect::from_min_max(to_screen(c.x, c.y), to_screen(c.right(), c.bottom()));
                let (p, q) = match edge {
                    Edge::Left => (Pos2::new(r.left(), r.top() + a * r.height()), Pos2::new(r.left(), r.top() + b * r.height())),
                    Edge::Right => (Pos2::new(r.right(), r.top() + a * r.height()), Pos2::new(r.right(), r.top() + b * r.height())),
                    Edge::Top => (Pos2::new(r.left() + a * r.width(), r.top()), Pos2::new(r.left() + b * r.width(), r.top())),
                    Edge::Bottom => (Pos2::new(r.left() + a * r.width(), r.bottom()), Pos2::new(r.left() + b * r.width(), r.bottom())),
                };
                painter.line_segment([p, q], Stroke::new(5.0_f32, CYAN.gamma_multiply(0.8)));
            }
        }

        if let Some((id, p)) = released {
            let x = (p.x - origin.x) / scale;
            let y = (p.y - origin.y) / scale;
            self.drag_pos.remove(&id);
            self.engine.node.update_desk(|d| {
                if let Some(c) = d.card_mut(&id) {
                    c.x = x;
                    c.y = y;
                }
                d.snap(&id);
                true
            });
        }
        if resp.clicked() {
            self.selected = None;
        }
        // Zoom controls.
        let zr = Rect::from_min_size(avail.right_bottom() - Vec2::new(130.0, 44.0), Vec2::new(120.0, 34.0));
        ui.put(zr, |ui: &mut egui::Ui| {
            ui.horizontal(|ui| {
                if ui.button(ic::MINUS).clicked() {
                    self.zoom = (self.zoom / 1.2).max(0.3);
                }
                if ui.button("Fit").clicked() {
                    self.zoom = 1.0;
                }
                if ui.button(ic::PLUS).clicked() {
                    self.zoom = (self.zoom * 1.2).min(4.0);
                }
            })
            .response
        });
    }

    // ---------------------------------------------------------------- devices page

    /// Left column: this PC, who is using it right now, and every paired device.
    fn device_list(&mut self, ctx: &egui::Context) {
        let (peers, watchers) = {
            let s = self.engine.state.lock();
            (s.peers.clone(), s.watchers.iter().map(|(k, v)| (k.clone(), *v)).collect::<Vec<_>>())
        };
        if self.selected.as_ref().is_none_or(|s| !peers.iter().any(|p| &p.id == s)) {
            self.selected = peers.iter().find(|p| p.online).or(peers.first()).map(|p| p.id.clone());
        }
        egui::SidePanel::left("devices").resizable(false).exact_width(270.0).frame(egui::Frame::new().fill(PANEL).inner_margin(14)).show(ctx, |ui| {
            for (w, control) in &watchers {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} {} {}", ic::BROADCAST, name(&peers, w), if *control { "controls this screen" } else { "views this screen" })).color(CYAN));
                    if ui.small_button("Stop").clicked() {
                        self.engine.stop_sharing_with(w);
                    }
                });
            }
            ui.label(RichText::new("Your devices").size(15.0).strong());
            ui.add_space(4.0);
            for p in &peers {
                let sel = self.selected.as_deref() == Some(&p.id);
                let fill = if sel { CARD } else { TILE };
                let mut picked = false;
                egui::Frame::new().fill(fill).corner_radius(10).inner_margin(10).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let name = ui.add(egui::Label::new(RichText::new(format!("{} {}", kind_icon(p.kind), p.name)).size(15.0).color(Color32::WHITE)).sense(Sense::click()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut on = !p.paused;
                            if toggle(ui, &mut on).on_hover_text(if on { "Disconnect (until you switch it back on)" } else { "Connect" }).changed() {
                                self.engine.node.set_paused(&p.id, !on);
                            }
                        });
                        picked |= name.clicked();
                    });
                    let status = if p.paused { RichText::new("disconnected").color(MUTED) } else if p.online { RichText::new("connected").color(Color32::LIGHT_GREEN) } else { RichText::new("offline").color(MUTED) };
                    picked |= ui.add(egui::Label::new(status.small()).sense(Sense::click())).clicked();
                });
                if picked {
                    self.selected = Some(p.id.clone());
                    self.page = Page::Devices;
                }
                ui.add_space(6.0);
            }
            ui.add_space(8.0);
            if ui.add(egui::Button::new(RichText::new(format!("{}  Add device", ic::PLUS)).strong()).min_size(Vec2::new(240.0, 34.0))).clicked() {
                self.pair_open = true;
                self.engine.node.scan();
            }
        });
    }

    /// Main area: everything you can do with the selected device, as six tiles.
    fn device_page(&mut self, ui: &mut egui::Ui) {
        let peer = self.selected.as_ref().and_then(|s| self.engine.state.lock().peers.iter().find(|p| &p.id == s).cloned());
        let Some(p) = peer else {
            ui.add_space(80.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Welcome to Trinix Ultra").size(26.0).color(GOLD));
                ui.add_space(8.0);
                ui.label(RichText::new("Pair your tablet, phone or another PC to share screens, keyboard & mouse, clipboard, files and sound.").color(MUTED));
                ui.add_space(16.0);
                if ui.add(egui::Button::new(RichText::new(format!("{}  Add your first device", ic::PLUS)).size(17.0)).min_size(Vec2::new(260.0, 44.0))).clicked() {
                    self.pair_open = true;
                    self.engine.node.scan();
                }
            });
            return;
        };
        let me = self.engine.node.id();
        let (card, _viewing, sending, playing, wanted) = {
            let s = self.engine.state.lock();
            (
                s.desk.card(&p.id).cloned(),
                s.viewers.contains_key(&p.id),
                s.sending.iter().filter(|(_, x)| x == &p.id).map(|(a, _)| *a).collect::<Vec<_>>(),
                s.playing.iter().filter(|(x, _)| x == &p.id).map(|(_, a)| *a).collect::<Vec<_>>(),
                s.wanted.iter().filter(|(x, _)| x == &p.id).map(|(_, a)| *a).collect::<Vec<_>>(),
            )
        };
        let caps = p.info.as_ref().map(|i| i.caps.clone()).unwrap_or_default();
        let role = card.as_ref().map(|c| c.role).unwrap_or_default();
        let _ = &me;
        let touching = !self.engine.node.desk().shared_edges(&p.id, &|_| true).is_empty();

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(format!("{} {}", kind_icon(p.kind), p.name)).size(24.0).strong());
                    let status = if p.paused {
                        RichText::new("Connection switched off").color(MUTED)
                    } else if p.online {
                        RichText::new("Connected · switch on what you want to use").color(Color32::LIGHT_GREEN)
                    } else {
                        RichText::new("Offline · open Trinix Ultra on it, same Wi-Fi").color(MUTED)
                    };
                    ui.label(status);
                });
            });
            ui.add_space(14.0);
            let w = (ui.available_width() - 36.0).clamp(320.0, 980.0);
            let live = p.online && !p.paused;
            let off_reason = if p.paused { "Connection is switched off" } else { "Device is offline" };
            let name = p.name.clone();
            let is_pc = p.kind != DeviceKind::Android;
            let shown_here = role_here_from(&self.engine, &p.id);
            let edge_on = card.as_ref().is_some_and(|c| c.edge) && role == Role::Own;
            let use_mic = playing.contains(&AudioSource::Mic) || wanted.contains(&AudioSource::Mic);
            let lend_mic = sending.contains(&AudioSource::Mic);
            let my_sound = sending.contains(&AudioSource::System);
            let its_sound = wanted.contains(&AudioSource::System) || playing.contains(&AudioSource::System);
            let clip_on = p.perms.clipboard;
            let io_on = edge_on || use_mic || lend_mic || my_sound || its_sound;
            let casting = self.engine.casting_to(&p.id);

            // 1. Share controls & sound
            let reason1 = (!live).then_some(off_reason);
            if section(ui, w, ic::ARROWS_LEFT_RIGHT, "Share controls & sound", "Keyboard, mouse, clipboard, microphone and speakers, in both directions.", io_on, reason1) {
                if io_on {
                    self.engine.set_io(&p.id, false);
                    for (src, here) in [(AudioSource::Mic, true), (AudioSource::System, true)] {
                        if here {
                            self.engine.request_audio(&p.id, src, false);
                        }
                    }
                    self.engine.send_audio(&p.id, AudioSource::Mic, false);
                    self.engine.send_audio(&p.id, AudioSource::System, false);
                } else {
                    self.engine.set_role(&p.id, Role::Own, "");
                    self.engine.set_io(&p.id, true);
                    self.place_beside(&p.id);
                    if !p.perms.clipboard {
                        let mut perms = p.perms.clone();
                        perms.clipboard = true;
                        self.engine.node.set_permissions(&p.id, perms);
                    }
                }
            }
            if io_on && live {
                ui.horizontal(|ui| {
                    ui.add_space(44.0);
                    ui.vertical(|ui| {
                        let rows: Vec<(u8, &str, String, bool, Option<&str>)> = vec![
                            (0, "Keyboard & mouse", if touching { format!("Move the pointer across the edge you share with {name} (Arrange screens). Works both ways.") } else { "Turning it on places it beside this screen.".into() }, edge_on, casting.then_some("Not while this screen is shown on it")),
                            (1, "Clipboard", "Copy on one device, paste on the other. Follows the pointer.".into(), clip_on, None),
                            (2, "Use its microphone", format!("Appears here as \"{}\" in Teams, OBS and every app.", crate::platform::audio::MIC_NAME), use_mic, if !caps.audio_out.contains(&AudioSource::Mic) { Some("It has no microphone to share") } else if !self.mic_ready { Some("Needs the virtual microphone driver: use Install below") } else { None }),
                            (3, "Lend it my microphone", format!("This PC's microphone becomes a microphone on {name}."), lend_mic, (!is_pc).then_some("Phones and tablets can't use a remote microphone")),
                            (4, "Play my sound on it", "This PC's speakers go quiet while it plays there.".into(), my_sound, if !caps.audio_play { Some("It can't play sound") } else if its_sound { Some("Turn off Play its sound here first (it would echo)") } else { None }),
                            (5, "Play its sound here", format!("Hear {name} through this PC's speakers."), its_sound, if !caps.audio_out.contains(&AudioSource::System) { Some("It can't send its sound") } else if my_sound { Some("Turn off Play my sound on it first (it would echo)") } else { None }),
                        ];
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            if ui.button(format!("{}  Arrange screens", ic::ARROWS_OUT_CARDINAL)).on_hover_text("Place the screens like they sit on your desk; the pointer crosses where they touch.").clicked() {
                                self.page = Page::Arrange;
                            }
                        });
                        if !self.mic_ready && caps.audio_out.contains(&AudioSource::Mic) {
                            ui.horizontal(|ui| {
                                ui.add_space(10.0);
                                let label = if self.mic_installing { "Installing… approve the Windows prompt" } else { "Install virtual microphone (one click)" };
                                if ui.add_enabled(!self.mic_installing, egui::Button::new(format!("{}  {label}", ic::DOWNLOAD_SIMPLE))).clicked() {
                                    self.mic_installing = true;
                                    let engine = self.engine.clone();
                                    let flag = self.mic_install_done.clone();
                                    std::thread::spawn(move || {
                                        match crate::platform::audio::install_virtual_mic() {
                                            Ok(()) => engine.toast("Virtual microphone installed"),
                                            Err(e) => engine.toast(format!("Virtual microphone: {e:#}")),
                                        }
                                        flag.store(true, std::sync::atomic::Ordering::Release);
                                    });
                                }
                            });
                        }
                        for (id, title, desc, on, why) in rows {
                            if sub_row(ui, w - 26.0, title, &desc, on, why) {
                                match id {
                                    0 => {
                                        self.engine.set_io(&p.id, !on);
                                        if !on {
                                            self.place_beside(&p.id);
                                        }
                                    }
                                    1 => {
                                        let mut perms = p.perms.clone();
                                        perms.clipboard = !on;
                                        self.engine.node.set_permissions(&p.id, perms);
                                    }
                                    2 => self.engine.request_audio(&p.id, AudioSource::Mic, !on),
                                    3 => self.engine.send_audio(&p.id, AudioSource::Mic, !on),
                                    4 => self.engine.send_audio(&p.id, AudioSource::System, !on),
                                    _ => self.engine.request_audio(&p.id, AudioSource::System, !on),
                                }
                            }
                        }
                    });
                });
            }
            ui.add_space(10.0);

            // 2. Show my screen on it
            let cast_desc = if self.has_virtual_display {
                format!("Use {name} as a display of this PC: extend, duplicate, or only that screen. Touching {name} works like a touchscreen.")
            } else {
                format!("Duplicates this screen on {name}; touching {name} works like a touchscreen. To extend onto it, install the virtual display below.")
            };
            let reason2 = if !live { Some(off_reason) } else if shown_here { Some("It is showing its screen here right now") } else { None };
            if section(ui, w, ic::SCREENCAST, &format!("Show my screen on {name}"), &cast_desc, casting, reason2) {
                self.engine.cast(&p.id, !casting);
            }
            ui.add_space(4.0);
            let mode = if casting { self.engine.display_mode(&p.id) } else { None };
            if let Some(m) = mode_picker(ui, mode, &self.modes, reason2.is_none(), true) {
                self.engine.set_display_mode(&p.id, m);
            }
            if !self.has_virtual_display {
                ui.horizontal(|ui| {
                    ui.add_space(44.0);
                    let label = if self.vd_installing { "Installing… approve the Windows prompt" } else { "Install virtual display (one click)" };
                    if ui.add_enabled(!self.vd_installing, egui::Button::new(format!("{}  {label}", ic::DOWNLOAD_SIMPLE))).on_hover_text("Installs a small signed display driver that comes with Trinix Ultra (no other apps). Afterwards the other device shows up in Settings > Display.").clicked() {
                        self.vd_installing = true;
                        let engine = self.engine.clone();
                        let flag = self.vd_done.clone();
                        std::thread::spawn(move || {
                            match crate::platform::install_virtual_display() {
                                Ok(()) => engine.toast("Virtual display installed"),
                                Err(e) => engine.toast(format!("Virtual display: {e:#}")),
                            }
                            flag.store(true, std::sync::atomic::Ordering::Release);
                        });
                    }
                });
            }
            ui.add_space(10.0);

            // 3. Let it show its screen here
            let mut allow = p.perms.project;
            let reason3 = None;
            let desc3 = if shown_here { format!("{name} is showing its screen here now.") } else { format!("When {name} shows its screen here, it opens in a window you can make full screen.") };
            if section(ui, w, ic::MONITOR_PLAY, &format!("Let {name} show its screen here"), &desc3, allow, reason3) {
                allow = !allow;
                let mut perms = p.perms.clone();
                perms.project = allow;
                self.engine.node.set_permissions(&p.id, perms);
                if !allow {
                    self.engine.stop_view(&p.id);
                }
            }
            if live && allow && !caps.display_modes.is_empty() && !casting {
                ui.add_space(4.0);
                let mode = if shown_here { self.engine.state.lock().host_display.get(&p.id).copied() } else { None };
                if let Some(m) = mode_picker(ui, mode, &caps.display_modes, true, false) {
                    self.engine.ask_display_mode(&p.id, m);
                }
            }
            if shown_here {
                ui.horizontal(|ui| {
                    ui.add_space(44.0);
                    if ui.button(format!("{}  Open its screen", ic::MONITOR_PLAY)).clicked() {
                        self.page = Page::Viewer(p.id.clone());
                    }
                });
            }
            ui.add_space(16.0);

            // Files
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(RichText::new(format!("{}  Files", ic::FILES)).size(16.0).strong());
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                if ui.add_enabled(live && caps.files, egui::Button::new(RichText::new(format!("{}  Send files…", ic::UPLOAD_SIMPLE)).size(15.0)).min_size(Vec2::new(170.0, 36.0))).clicked() {
                    let engine = self.engine.clone();
                    let peer = p.id.clone();
                    std::thread::spawn(move || {
                        if let Some(files) = rfd::FileDialog::new().set_title("Send files").pick_files() {
                            engine.send_files(&peer, files);
                        }
                    });
                }
                if ui.add(egui::Button::new(RichText::new(format!("{}  Received files", ic::FOLDER_OPEN)).size(15.0)).min_size(Vec2::new(170.0, 36.0))).clicked() {
                    let _ = std::fs::create_dir_all(self.engine.downloads_dir());
                    open_path(self.engine.downloads_dir());
                }
                ui.add_space(12.0);
                let mut acc = p.perms.files;
                if toggle(ui, &mut acc).changed() {
                    let mut perms = p.perms.clone();
                    perms.files = acc;
                    self.engine.node.set_permissions(&p.id, perms);
                }
                ui.label(RichText::new(format!("Accept files from {name}")).color(MUTED));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(RichText::new("Ctrl+Alt+Backspace always brings keyboard and mouse back to this PC.").color(MUTED));
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.collapsing("More options", |ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new("What it may do on this PC").strong());
                        let mut perms = p.perms.clone();
                        let mut changed = false;
                        ui.horizontal(|ui| {
                            ui.label("Control this PC:");
                            for (c, l) in [(Consent::Always, "Always"), (Consent::Ask, "Ask"), (Consent::Never, "Never")] {
                                changed |= ui.selectable_value(&mut perms.control, c, l).changed();
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("View this screen:");
                            for (c, l) in [(Consent::Always, "Always"), (Consent::Ask, "Ask"), (Consent::Never, "Never")] {
                                changed |= ui.selectable_value(&mut perms.view, c, l).changed();
                            }
                        });
                        if changed {
                            self.engine.node.set_permissions(&p.id, perms);
                        }
                        ui.add_space(8.0);
                        if ui.button(RichText::new("Forget this device").color(Color32::LIGHT_RED)).clicked() {
                            self.engine.node.forget(&p.id);
                            self.selected = None;
                        }
                    });
                });
            });
        });
    }

    /// Put a device next to this one if it touches nothing.
    fn place_beside(&self, id: &str) {
        let me = self.engine.node.id();
        let desk = self.engine.node.desk();
        if !desk.shared_edges(id, &|_| true).is_empty() {
            return;
        }
        let Some(mine) = desk.card(&me).cloned() else { return };
        self.engine.node.update_desk(|d| {
            let Some(c) = d.card_mut(id) else { return false };
            c.x = mine.right();
            c.y = mine.y + (mine.h - c.h) / 2.0;
            true
        });
    }

    // ---------------------------------------------------------------- viewer

    fn viewer(&mut self, ui: &mut egui::Ui, peer: &str) {
        let ctx = ui.ctx().clone();
        let (status, control, fps, w, h, has, by_role) = {
            let mut s = self.engine.state.lock();
            let Some(v) = s.viewers.get_mut(peer) else {
                drop(s);
                self.page = Page::Devices;
                return;
            };
            if v.fresh {
                if let Some(pic) = &v.picture {
                    let img = egui::ColorImage::from_rgba_unmultiplied([pic.w, pic.h], &pic.rgba);
                    match self.textures.get_mut(peer) {
                        Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                        None => {
                            self.textures.insert(peer.to_string(), ctx.load_texture(format!("v-{peer}"), img, egui::TextureOptions::LINEAR));
                        }
                    }
                }
                v.fresh = false;
            }
            (v.status.clone(), v.control, v.fps, v.picture.as_ref().map(|p| p.w).unwrap_or(0), v.picture.as_ref().map(|p| p.h).unwrap_or(0), v.picture.is_some(), v.by_role)
        };
        let peers = self.engine.state.lock().peers.clone();
        if !self.fullscreen {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new(name(&peers, peer)).strong());
                ui.label(RichText::new(format!("{status} · {fps:.0} fps")).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !by_role && ui.button(format!("{}  Stop", ic::STOP)).clicked() {
                        self.engine.stop_view(peer);
                        self.page = Page::Devices;
                    }
                    if ui.button(format!("{}  Full screen", ic::CORNERS_OUT)).clicked() {
                        self.fullscreen = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                    }
                });
            });
        }
        if self.fullscreen && ctx.input(|i| i.key_pressed(egui::Key::F11) || (i.key_pressed(egui::Key::Escape) && i.modifiers.shift)) {
            self.fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        let avail = ui.available_rect_before_wrap();
        if !has {
            ui.painter().text(avail.center(), Align2::CENTER_CENTER, &status, FontId::proportional(16.0), MUTED);
            return;
        }
        let scale = (avail.width() / w as f32).min(avail.height() / h as f32);
        let rect = Rect::from_center_size(avail.center(), Vec2::new(w as f32, h as f32) * scale);
        if let Some(t) = self.textures.get(peer) {
            ui.painter().image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        let resp = ui.interact(rect, ui.id().with("viewer"), Sense::click_and_drag());
        let hovered = resp.hovered() || resp.dragged();
        if self.fullscreen {
            ui.painter().text(avail.left_top() + Vec2::new(8.0, 8.0), Align2::LEFT_TOP, "Shift+Esc or F11 leaves full screen", FontId::proportional(11.0), MUTED.gamma_multiply(0.5));
        }
        self.engine.set_window_focus(peer, control && hovered);
        if !control || !hovered {
            return;
        }
        // Forward input.
        let events = ctx.input(|i| i.events.clone());
        let mods = ctx.input(|i| i.modifiers);
        for (was, now, code) in [(self.viewer_mods.ctrl, mods.ctrl, keys::KEY_LEFTCTRL), (self.viewer_mods.shift, mods.shift, keys::KEY_LEFTSHIFT), (self.viewer_mods.alt, mods.alt, keys::KEY_LEFTALT)] {
            if was != now {
                self.engine.viewer_input(peer, InputEvent::Key { c: code, d: now });
            }
        }
        self.viewer_mods = mods;
        for ev in events {
            match ev {
                egui::Event::PointerMoved(p) if rect.contains(p) => {
                    let n = ((p.x - rect.left()) / rect.width(), (p.y - rect.top()) / rect.height());
                    if self.last_abs != Some(n) {
                        self.last_abs = Some(n);
                        self.engine.viewer_input(peer, InputEvent::Abs { x: n.0, y: n.1 });
                    }
                }
                egui::Event::PointerButton { pos, button, pressed, .. } if rect.contains(pos) || !pressed => {
                    let b = match button {
                        egui::PointerButton::Primary => MouseButton::Left,
                        egui::PointerButton::Secondary => MouseButton::Right,
                        egui::PointerButton::Middle => MouseButton::Middle,
                        egui::PointerButton::Extra1 => MouseButton::Back,
                        egui::PointerButton::Extra2 => MouseButton::Forward,
                    };
                    self.engine.viewer_input(peer, InputEvent::Button { b, d: pressed });
                }
                egui::Event::MouseWheel { unit, delta, .. } => {
                    let (dx, dy) = match unit {
                        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => (delta.x, delta.y),
                        egui::MouseWheelUnit::Point => (delta.x / 50.0, delta.y / 50.0),
                    };
                    self.engine.viewer_input(peer, InputEvent::Wheel { dx: -dx, dy });
                }
                egui::Event::Key { key, pressed, repeat, .. } => {
                    if let Some(c) = keys::evdev_from_egui(key) {
                        if !repeat || pressed {
                            self.engine.viewer_input(peer, InputEvent::Key { c, d: pressed });
                            if repeat {
                                self.engine.viewer_input(peer, InputEvent::Key { c, d: false });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // ---------------------------------------------------------------- dialogs

    fn pair_dialog(&mut self, ctx: &egui::Context) {
        if !self.pair_open {
            return;
        }
        let mut open = true;
        let mut close_now = false;
        egui::Window::new(RichText::new("Add a device").size(18.0).strong())
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(520.0, 460.0))
            .frame(egui::Frame::window(&ctx.style()).fill(PANEL).inner_margin(22))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (i, label) in [(0u8, format!("{}  Show a code here", ic::QR_CODE)), (1u8, format!("{}  Enter a code", ic::LINK))] {
                        let sel = self.pair_tab == i;
                        let b = egui::Button::new(RichText::new(label).size(14.5)).fill(if sel { CARD } else { TILE }).min_size(Vec2::new(236.0, 36.0));
                        if ui.add(b).clicked() {
                            self.pair_tab = i;
                        }
                    }
                });
                ui.add_space(16.0);
                if self.pair_tab == 0 {
                    self.pair_show_code(ui, ctx);
                } else if self.pair_enter_code(ui) {
                    close_now = true;
                }
            });
        if !open || close_now {
            self.pair_open = false;
            self.engine.node.close_pairing();
            self.pair_code = None;
            self.pair_digits = Default::default();
            self.engine.state.lock().pair_result = None;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }

    fn pair_show_code(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.pair_code.is_none() || self.engine.node.pairing_code().is_none() {
            let code = self.engine.node.open_pairing();
            let uri = self.engine.node.pairing_uri(&code);
            self.pair_qr = qr_texture(ctx, &uri);
            self.pair_code = Some(code);
            self.pair_since = Some(Instant::now());
        }
        let code = self.pair_code.clone().unwrap_or_default();
        ui.label(RichText::new("On your tablet or phone, open Add device and scan this QR code, or type the code.").color(MUTED));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if let Some(t) = &self.pair_qr {
                egui::Frame::new().fill(Color32::WHITE).corner_radius(10).inner_margin(8).show(ui, |ui| {
                    ui.image((t.id(), Vec2::splat(176.0)));
                });
            }
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    for (i, ch) in code.chars().enumerate() {
                        if i == 3 {
                            ui.add_space(8.0);
                        }
                        digit_box(ui, &ch.to_string());
                    }
                });
                ui.add_space(14.0);
                let ip = txu_core::node::local_ipv4().map(|i| i.to_string()).unwrap_or_default();
                ui.label(RichText::new(format!("{}  This PC: {ip}", ic::WIFI_HIGH)).color(MUTED));
                let left = 180u64.saturating_sub(self.pair_since.map(|t| t.elapsed().as_secs()).unwrap_or(0));
                ui.label(RichText::new(format!("Code expires in {}:{:02}", left / 60, left % 60)).color(MUTED));
                ui.add_space(8.0);
                if ui.button(format!("{}  New code", ic::ARROWS_CLOCKWISE)).clicked() {
                    self.pair_code = None;
                }
            });
        });
        if let Some((ok, msg)) = self.engine.state.lock().pair_result.clone() {
            ui.add_space(10.0);
            ui.label(RichText::new(msg).color(if ok { Color32::LIGHT_GREEN } else { Color32::LIGHT_RED }));
        }
    }

    /// Returns true when pairing succeeded (dialog can close).
    fn pair_enter_code(&mut self, ui: &mut egui::Ui) -> bool {
        let nearby = self.engine.state.lock().nearby.clone();
        ui.label(RichText::new("1. Choose the device").strong());
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
            if nearby.is_empty() {
                ui.label(RichText::new("Looking for devices on this network…").color(MUTED));
            }
            for n in &nearby {
                let sel = self.pair_addr == n.addr;
                let resp = egui::Frame::new().fill(if sel { CARD } else { TILE }).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(kind_icon(n.kind)).size(18.0));
                        ui.label(RichText::new(&n.name).size(15.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(&n.addr).color(MUTED)));
                    });
                });
                if ui.interact(resp.response.rect, ui.id().with(("near", &n.addr)), Sense::click()).clicked() {
                    self.pair_addr = n.addr.clone();
                }
                ui.add_space(4.0);
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("or address").color(MUTED));
            ui.add(egui::TextEdit::singleline(&mut self.pair_addr).hint_text("192.168.1.20").desired_width(180.0));
            if ui.small_button(format!("{} Search again", ic::ARROWS_CLOCKWISE)).clicked() {
                self.engine.node.scan();
            }
        });
        ui.add_space(14.0);
        ui.label(RichText::new("2. Type the 6-digit code shown on it").strong());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let mut focus_next: Option<usize> = None;
            for i in 0..6 {
                if i == 3 {
                    ui.add_space(8.0);
                }
                let id = ui.id().with(("pin", i));
                let before = self.pair_digits[i].clone();
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.pair_digits[i])
                        .id(id)
                        .font(FontId::proportional(26.0))
                        .horizontal_align(egui::Align::Center)
                        .desired_width(40.0)
                        .margin(egui::Margin::symmetric(4, 8)),
                );
                if r.changed() {
                    let digits: String = self.pair_digits[i].chars().filter(|c| c.is_ascii_digit()).collect();
                    if digits.len() > 1 {
                        // Pasted a whole code: spread it over the boxes.
                        for (k, ch) in digits.chars().take(6 - i).enumerate() {
                            self.pair_digits[i + k] = ch.to_string();
                        }
                        focus_next = Some((i + digits.len()).min(5));
                    } else {
                        let new = digits.chars().last().map(|c| c.to_string()).unwrap_or_default();
                        let advanced = !new.is_empty() && new != before;
                        self.pair_digits[i] = new;
                        if advanced && i < 5 {
                            focus_next = Some(i + 1);
                        }
                    }
                }
                if r.has_focus() && self.pair_digits[i].is_empty() && i > 0 && ui.input(|inp| inp.key_pressed(egui::Key::Backspace)) && before.is_empty() {
                    focus_next = Some(i - 1);
                }
            }
            if let Some(n) = focus_next {
                ui.memory_mut(|m| m.request_focus(ui.id().with(("pin", n))));
            }
        });
        let code: String = self.pair_digits.concat();
        ui.add_space(14.0);
        let ready = code.len() == 6 && !self.pair_addr.trim().is_empty();
        let pairing = self.engine.state.lock().pair_result.is_none() && self.pair_started;
        if ui.add_enabled(ready && !pairing, egui::Button::new(RichText::new(if pairing { "Pairing…" } else { "Pair" }).size(16.0).strong()).min_size(Vec2::new(476.0, 40.0)).fill(CARD)).clicked() {
            self.engine.state.lock().pair_result = None;
            self.pair_started = true;
            self.engine.node.pair(self.pair_addr.trim(), &code);
        }
        if let Some((ok, msg)) = self.engine.state.lock().pair_result.clone() {
            self.pair_started = false;
            ui.add_space(8.0);
            ui.label(RichText::new(if ok { format!("{}  Paired", ic::CHECK_CIRCLE) } else { format!("{}  {msg}", ic::WARNING_CIRCLE) }).color(if ok { Color32::LIGHT_GREEN } else { Color32::LIGHT_RED }));
            if ok {
                return true;
            }
        }
        false
    }

    fn settings_dialog(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Settings").open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Device name");
                ui.text_edit_singleline(&mut self.name_edit);
                if ui.button("Save").clicked() && !self.name_edit.trim().is_empty() {
                    self.engine.node.set_name(self.name_edit.trim().to_string());
                    crate::save_name(self.name_edit.trim());
                }
            });
            ui.label(format!("Device ID {}", self.engine.node.id()));
            ui.label(format!("Listening on TCP {} · discovery UDP {}", self.engine.node.port(), txu_core::DISCOVERY_PORT));
            ui.separator();
            let kvm = self.engine.state.lock().kvm_status.clone();
            ui.label(format!("Keyboard & mouse sharing: {}", if kvm.is_empty() { "waiting for a device beside this screen" } else { &kvm }));
            if ui.button("Retry keyboard & mouse sharing").clicked() {
                self.engine.retry_edges();
            }
            if ui.button("Open received files").clicked() {
                let _ = std::fs::create_dir_all(self.engine.downloads_dir());
                open_path(self.engine.downloads_dir());
            }
        });
        if !open {
            self.settings_open = false;
        }
    }

    /// "Second screen only" took effect: keep it, or the screens come back.
    fn display_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = self.engine.state.lock().display_confirm.clone() else { return };
        let left = c.until.saturating_duration_since(Instant::now()).as_secs() + 1;
        let whose = if c.mine { "This PC's own screen is".to_string() } else { format!("The own screen of {} is", name(&self.engine.state.lock().peers, &c.peer)) };
        egui::Window::new("Keep this display setup?").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.label(RichText::new(format!("{whose} off. It comes back on in {left} s unless you keep this.")).size(15.0));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (label, keep) in [("Keep", true), ("Turn it back on", false)] {
                    if ui.button(label).clicked() {
                        if c.mine {
                            self.engine.confirm_only(&c.peer, keep);
                        } else {
                            self.engine.node.send_ctrl(&c.peer, &txu_core::Ctrl::DisplayKeep { keep });
                            self.engine.state.lock().display_confirm = None;
                        }
                    }
                }
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }

    fn prompt_dialog(&mut self, ctx: &egui::Context) {
        let Some(p) = self.engine.state.lock().prompts.front().cloned() else { return };
        let peers = self.engine.state.lock().peers.clone();
        let who = name(&peers, &p.peer);
        egui::Window::new("Allow?").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| match p.kind {
            PromptKind::View { control, extend } => {
                let what = if extend { "use this PC as an extended display" } else if control { "view and control this screen" } else { "view this screen" };
                ui.label(RichText::new(format!("{who} wants to {what}.")).size(16.0));
                ui.horizontal(|ui| {
                    if ui.button("Allow").clicked() {
                        self.engine.answer(true, control);
                    }
                    if control && ui.button("View only").clicked() {
                        self.engine.answer(true, false);
                    }
                    if ui.button("Deny").clicked() {
                        self.engine.answer(false, false);
                    }
                });
            }
            PromptKind::Control => {
                if ui.button("OK").clicked() {
                    self.engine.answer(true, true);
                }
            }
        });
    }
}

/// A big mode tile: icon, title, one-line description; highlighted while on.
fn tile(ui: &mut egui::Ui, w: f32, active: bool, enabled: bool, icon: &str, title: &str, desc: &str) -> bool {
    let size = Vec2::new(w, 118.0);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let fill = if active { CARD } else if hovered { TILE_HOVER } else { TILE };
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(14), fill, Stroke::new(1.0_f32, if active { Color32::from_white_alpha(70) } else { Color32::from_white_alpha(20) }), StrokeKind::Inside);
    let tc = if enabled { Color32::WHITE } else { MUTED.gamma_multiply(0.7) };
    p.text(rect.left_top() + Vec2::new(16.0, 12.0), Align2::LEFT_TOP, icon, FontId::proportional(28.0), tc);
    p.text(rect.left_top() + Vec2::new(16.0, 50.0), Align2::LEFT_TOP, title, FontId::proportional(17.0), tc);
    // On/off switch.
    let track = Rect::from_min_size(rect.right_top() + Vec2::new(-58.0, 16.0), Vec2::new(42.0, 24.0));
    let on_col = if enabled { Color32::from_rgb(230, 230, 230) } else { Color32::from_rgb(90, 90, 90) };
    p.rect_filled(track, CornerRadius::same(12), if active { on_col } else { Color32::from_rgb(60, 60, 60) });
    let knob_x = if active { track.right() - 12.0 } else { track.left() + 12.0 };
    p.circle_filled(Pos2::new(knob_x, track.center().y), 9.0, if active { Color32::from_rgb(25, 25, 25) } else { Color32::from_rgb(170, 170, 170) });
    let galley = p.layout(desc.to_string(), FontId::proportional(12.0), if enabled { MUTED } else { Color32::from_rgb(200, 150, 90) }, w - 32.0);
    p.galley(rect.left_top() + Vec2::new(16.0, 76.0), galley, MUTED);
    resp.on_hover_text(desc).clicked()
}

/// Wide section card with an on/off switch. Returns true when clicked.
fn section(ui: &mut egui::Ui, w: f32, icon: &str, title: &str, desc: &str, on: bool, unavailable: Option<&str>) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.add_space(18.0);
        let enabled = unavailable.is_none();
        let galley_w = w - 140.0;
        let desc_text = unavailable.unwrap_or(desc);
        let galley = ui.painter().layout(desc_text.to_string(), FontId::proportional(12.5), MUTED, galley_w);
        let h = 58.0 + galley.size().y;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), if enabled { Sense::click() } else { Sense::hover() });
        let p = ui.painter();
        let fill = if on { CARD } else if enabled && resp.hovered() { TILE_HOVER } else { TILE };
        p.rect(rect, CornerRadius::same(14), fill, Stroke::new(1.0_f32, Color32::from_white_alpha(if on { 70 } else { 20 })), StrokeKind::Inside);
        let tc = if enabled { Color32::WHITE } else { MUTED.gamma_multiply(0.7) };
        p.text(rect.left_top() + Vec2::new(18.0, 16.0), Align2::LEFT_TOP, icon, FontId::proportional(26.0), tc);
        p.text(rect.left_top() + Vec2::new(60.0, 16.0), Align2::LEFT_TOP, title, FontId::proportional(17.0), tc);
        let col = if enabled { MUTED } else { Color32::from_rgb(200, 150, 90) };
        let galley = p.layout(desc_text.to_string(), FontId::proportional(12.5), col, galley_w);
        p.galley(rect.left_top() + Vec2::new(60.0, 42.0), galley, col);
        draw_switch(p, Rect::from_min_size(Pos2::new(rect.right() - 64.0, rect.top() + 16.0), Vec2::new(46.0, 26.0)), on, enabled);
        clicked = resp.clicked();
    });
    clicked
}

/// Extend / Duplicate / Second screen only. Returns the mode clicked.
fn mode_picker(ui: &mut egui::Ui, current: Option<DisplayMode>, available: &[DisplayMode], enabled: bool, settings: bool) -> Option<DisplayMode> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.add_space(44.0);
        for (m, icon, label, help) in [
            (DisplayMode::Extend, ic::SPLIT_HORIZONTAL, "Extend", "An extra monitor next to the PC's own screen"),
            (DisplayMode::Duplicate, ic::COPY, "Duplicate", "The same picture on both screens"),
            (DisplayMode::Only, ic::MONITOR, "Second screen only", "The PC's own screen turns off. It comes back on when you stop, disconnect or close the app"),
        ] {
            let on = current == Some(m);
            let supported = available.contains(&m);
            let text = RichText::new(format!("{icon}  {label}")).color(if on { Color32::from_rgb(20, 20, 20) } else { Color32::WHITE });
            let button = egui::Button::new(text).fill(if on { GOLD } else { TILE }).min_size(Vec2::new(120.0, 32.0));
            let why = if m == DisplayMode::Only { "Needs KDE Plasma on Linux, or the virtual display on Windows" } else { "Needs the virtual display" };
            if ui.add_enabled(enabled && supported, button).on_hover_text(help).on_disabled_hover_text(if supported { "Not available right now" } else { why }).clicked() && !on {
                picked = Some(m);
            }
        }
        if settings && ui.button(format!("{}  Display settings", ic::SLIDERS_HORIZONTAL)).on_hover_text("Resolution, position and scale in your system settings").clicked() {
            crate::platform::displays::open_settings();
        }
    });
    picked
}

/// Sub-option row inside an expanded section.
fn sub_row(ui: &mut egui::Ui, w: f32, title: &str, desc: &str, on: bool, unavailable: Option<&str>) -> bool {
    let enabled = unavailable.is_none();
    let text = unavailable.unwrap_or(desc);
    let galley = ui.painter().layout(text.to_string(), FontId::proportional(12.0), MUTED, w - 110.0);
    let h = 34.0 + galley.size().y;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    if enabled && resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(10), TILE);
    }
    let tc = if enabled { Color32::WHITE } else { MUTED.gamma_multiply(0.7) };
    p.text(rect.left_top() + Vec2::new(14.0, 8.0), Align2::LEFT_TOP, title, FontId::proportional(15.0), tc);
    let col = if enabled { MUTED } else { Color32::from_rgb(200, 150, 90) };
    let galley = p.layout(text.to_string(), FontId::proportional(12.0), col, w - 110.0);
    p.galley(rect.left_top() + Vec2::new(14.0, 28.0), galley, col);
    draw_switch(p, Rect::from_min_size(Pos2::new(rect.right() - 60.0, rect.top() + 8.0), Vec2::new(42.0, 24.0)), on, enabled);
    ui.add_space(2.0);
    resp.clicked()
}

fn draw_switch(p: &egui::Painter, track: Rect, on: bool, enabled: bool) {
    let on_col = if enabled { Color32::from_rgb(230, 230, 230) } else { Color32::from_rgb(90, 90, 90) };
    p.rect_filled(track, CornerRadius::same((track.height() / 2.0) as u8), if on { on_col } else { Color32::from_rgb(60, 60, 60) });
    let r = track.height() / 2.0 - 3.0;
    let x = if on { track.right() - track.height() / 2.0 } else { track.left() + track.height() / 2.0 };
    p.circle_filled(Pos2::new(x, track.center().y), r, if on { Color32::from_rgb(25, 25, 25) } else { Color32::from_rgb(170, 170, 170) });
}

/// Is `peer` currently showing its screen on this device?
fn role_here_from(engine: &Engine, peer: &str) -> bool {
    let me = engine.node.id();
    engine.state.lock().desk.card(&me).is_some_and(|c| c.role != Role::Own && c.host == peer)
}

/// One large read-only digit box (pairing code display).
fn digit_box(ui: &mut egui::Ui, d: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 56.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(8), TILE, Stroke::new(1.0_f32, Color32::from_white_alpha(40)), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, d, FontId::proportional(28.0), Color32::WHITE);
}

/// Small on/off switch widget.
fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(46.0, 26.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(13), if *on { Color32::from_rgb(230, 230, 230) } else { Color32::from_rgb(60, 60, 60) });
    let x = if *on { rect.right() - 13.0 } else { rect.left() + 13.0 };
    p.circle_filled(Pos2::new(x, rect.center().y), 10.0, if *on { Color32::from_rgb(25, 25, 25) } else { Color32::from_rgb(170, 170, 170) });
    resp
}

fn name(peers: &[PeerStatus], id: &str) -> String {
    peers.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| txu_core::short_id(id))
}

fn short_path(p: &str) -> String {
    match dirs::home_dir() {
        Some(h) => p.replacen(&h.display().to_string(), "~", 1),
        None => p.to_string(),
    }
}

fn qr_texture(ctx: &egui::Context, text: &str) -> Option<TextureHandle> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let w = code.width();
    let quiet = 2;
    let size = w + quiet * 2;
    let mut img = egui::ColorImage::new([size, size], Color32::WHITE);
    for y in 0..w {
        for x in 0..w {
            if code[(x, y)] == qrcode::Color::Dark {
                img[(x + quiet, y + quiet)] = Color32::BLACK;
            }
        }
    }
    Some(ctx.load_texture("pair-qr", img, egui::TextureOptions::NEAREST))
}

pub fn open_url(url: &str) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
}

pub fn open_path(p: &std::path::Path) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(p).spawn();
}
