#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, mpsc};

use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::{Document, DocumentConfig, UserAgentStylesheet};
use blitz_html::HtmlDocument;
use blitz_paint::paint_scene;
use blitz_traits::shell::{ColorScheme, Viewport};
use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, ResizeDirection, Shadow, Stroke};
use url::Url;
use wry::{
    Rect, Theme, WebView, WebViewBuilder,
    dpi::{PhysicalPosition, PhysicalSize},
};
#[cfg(windows)]
use wry::{WebViewBuilderExtWindows, WebViewExtWindows};

// This holds the Win98 color palette used by every widget.
const WIN98_BG: Color32 = Color32::from_rgb(192, 192, 192);
const WIN98_LIGHT: Color32 = Color32::WHITE;
const WIN98_MID: Color32 = Color32::from_rgb(223, 223, 223);
const WIN98_SHADOW: Color32 = Color32::from_rgb(128, 128, 128);
const WIN98_DARK: Color32 = Color32::BLACK;
const WIN98_NAVY: Color32 = Color32::from_rgb(0, 0, 128);
const WIN98_BLUE_END: Color32 = Color32::from_rgb(16, 132, 208);
const WIN98_TEAL: Color32 = Color32::from_rgb(0, 128, 128);

// This does hold the page that the browser opens by default.
const DEFAULT_URL: &str = "https://searchbare.com/";

// This makes egui look like Win98 and it relies on the WIN98_* colors.
fn apply_win98_style(ctx: &egui::Context) {
    ctx.tessellation_options_mut(|t| t.feathering = false);

    let mut style = (*ctx.global_style()).clone();
    style.override_font_id = Some(FontId::monospace(12.5));
    style.spacing.item_spacing = egui::vec2(6.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);

    let mut v = egui::Visuals::light();
    v.panel_fill = WIN98_BG;
    v.window_fill = WIN98_BG;
    v.faint_bg_color = WIN98_BG;
    v.extreme_bg_color = WIN98_LIGHT;
    v.text_edit_bg_color = Some(WIN98_LIGHT);
    v.override_text_color = Some(WIN98_DARK);
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.selection.bg_fill = WIN98_NAVY;
    v.selection.stroke = Stroke::new(1.0, WIN98_LIGHT);
    v.text_cursor.stroke = Stroke::new(1.0, WIN98_DARK);

    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::ZERO;
        w.expansion = 0.0;
        w.bg_fill = WIN98_BG;
        w.weak_bg_fill = WIN98_BG;
        w.fg_stroke = Stroke::new(1.0, WIN98_DARK);
        w.bg_stroke = Stroke::new(1.0, WIN98_SHADOW);
    }

    style.visuals = v;
    ctx.set_global_style(style);
}

// This draws a raised or sunken Win98 bevel and it relies on the WIN98_* colors.
fn draw_bevel(painter: &egui::Painter, rect: egui::Rect, sunken: bool) {
    let (tl_outer, tl_inner, br_inner, br_outer) = if sunken {
        (WIN98_SHADOW, WIN98_DARK, WIN98_MID, WIN98_LIGHT)
    } else {
        (WIN98_LIGHT, WIN98_MID, WIN98_SHADOW, WIN98_DARK)
    };
    let draw_ring = |r: egui::Rect, tl: Color32, br: Color32| {
        let min = egui::pos2(r.min.x.round() + 0.5, r.min.y.round() + 0.5);
        let max = egui::pos2(r.max.x.round() - 0.5, r.max.y.round() - 0.5);
        let tr = egui::pos2(max.x, min.y);
        let bl = egui::pos2(min.x, max.y);
        painter.line_segment([bl, min], Stroke::new(1.0, tl));
        painter.line_segment([min, tr], Stroke::new(1.0, tl));
        painter.line_segment([tr, max], Stroke::new(1.0, br));
        painter.line_segment([max, bl], Stroke::new(1.0, br));
    };
    draw_ring(rect, tl_outer, br_outer);
    draw_ring(rect.shrink(1.0), tl_inner, br_inner);
}

// This draws a Win98 button and it relies on draw_bevel.
fn win98_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::monospace(12.5), WIN98_DARK);
    let size = galley.size() + egui::vec2(20.0, 10.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    ui.painter().rect_filled(rect, CornerRadius::ZERO, WIN98_BG);
    draw_bevel(ui.painter(), rect, pressed);
    let shift = if pressed {
        egui::vec2(1.0, 1.0)
    } else {
        egui::Vec2::ZERO
    };
    let text_pos = rect.center() - galley.size() * 0.5 + shift;
    ui.painter().galley(text_pos, galley, WIN98_DARK);
    resp
}

// This fills a rect with the Win98 title bar gradient and it relies on the navy and blue colors.
fn draw_title_gradient(painter: &egui::Painter, rect: egui::Rect) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), WIN98_NAVY);
    mesh.colored_vertex(rect.right_top(), WIN98_BLUE_END);
    mesh.colored_vertex(rect.right_bottom(), WIN98_BLUE_END);
    mesh.colored_vertex(rect.left_bottom(), WIN98_NAVY);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

// This draws a minimize, maximize or close button and it relies on draw_bevel and the kind value.
fn win98_caption_button(ui: &mut egui::Ui, kind: u8) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(16.0, 14.0), egui::Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    ui.painter().rect_filled(rect, CornerRadius::ZERO, WIN98_BG);
    draw_bevel(ui.painter(), rect, pressed);
    let shift = if pressed {
        egui::vec2(1.0, 1.0)
    } else {
        egui::Vec2::ZERO
    };
    let c = rect.center() + shift;
    let stroke = Stroke::new(1.5, WIN98_DARK);
    match kind {
        0 => {
            ui.painter().line_segment(
                [egui::pos2(c.x - 4.0, c.y + 3.0), egui::pos2(c.x + 3.0, c.y + 3.0)],
                stroke,
            );
        }
        1 => {
            let box_rect = egui::Rect::from_center_size(c, egui::vec2(8.0, 7.0));
            ui.painter()
                .rect_stroke(box_rect, CornerRadius::ZERO, Stroke::new(1.0, WIN98_DARK), egui::StrokeKind::Inside);
            ui.painter().line_segment(
                [box_rect.left_top() + egui::vec2(0.0, 1.0), box_rect.right_top() + egui::vec2(0.0, 1.0)],
                Stroke::new(1.0, WIN98_DARK),
            );
        }
        _ => {
            ui.painter().line_segment(
                [c + egui::vec2(-3.5, -3.5), c + egui::vec2(3.5, 3.5)],
                stroke,
            );
            ui.painter().line_segment(
                [c + egui::vec2(3.5, -3.5), c + egui::vec2(-3.5, 3.5)],
                stroke,
            );
        }
    }
    resp
}

// This starts a window resize when the pointer is near an edge and it relies on the egui viewport commands.
fn handle_edge_resize(ui: &egui::Ui, rect: egui::Rect) {
    if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let border = 5.0;
    let left = pos.x <= rect.min.x + border;
    let right = pos.x >= rect.max.x - border;
    let top = pos.y <= rect.min.y + border;
    let bottom = pos.y >= rect.max.y - border;
    let dir = match (left, right, top, bottom) {
        (true, _, true, _) => Some((ResizeDirection::NorthWest, egui::CursorIcon::ResizeNwSe)),
        (_, true, true, _) => Some((ResizeDirection::NorthEast, egui::CursorIcon::ResizeNeSw)),
        (true, _, _, true) => Some((ResizeDirection::SouthWest, egui::CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((ResizeDirection::SouthEast, egui::CursorIcon::ResizeNwSe)),
        (true, _, _, _) => Some((ResizeDirection::West, egui::CursorIcon::ResizeHorizontal)),
        (_, true, _, _) => Some((ResizeDirection::East, egui::CursorIcon::ResizeHorizontal)),
        (_, _, true, _) => Some((ResizeDirection::North, egui::CursorIcon::ResizeVertical)),
        (_, _, _, true) => Some((ResizeDirection::South, egui::CursorIcon::ResizeVertical)),
        _ => None,
    };
    if let Some((resize_dir, cursor)) = dir {
        ui.ctx().set_cursor_icon(cursor);
        if ui.input(|i| i.pointer.primary_pressed()) {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::BeginResize(resize_dir));
        }
    }
}

// This draws the draggable Win98 title bar and it relies on draw_title_gradient and win98_caption_button.
fn draw_win98_title_bar(ui: &mut egui::Ui, title: &str) {
    egui::Panel::top("win98_title_bar")
        .show_separator_line(false)
        .frame(egui::Frame::new().fill(WIN98_BG).inner_margin(Margin {
            left: 3,
            right: 3,
            top: 3,
            bottom: 0,
        }))
        .show(ui, |ui| {
            let bar_rect = egui::Rect::from_min_size(
                ui.cursor().min,
                egui::vec2(ui.available_width(), 20.0),
            );
            draw_title_gradient(ui.painter(), bar_rect);
            let drag_resp = ui.interact(
                bar_rect,
                ui.scope_id().with("title_drag"),
                egui::Sense::click_and_drag(),
            );
            if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag_resp.double_clicked() {
                let is_max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
            }

            let icon_rect = egui::Rect::from_min_size(
                bar_rect.min + egui::vec2(4.0, 4.0),
                egui::vec2(12.0, 12.0),
            );
            ui.painter()
                .rect_filled(icon_rect, CornerRadius::ZERO, WIN98_LIGHT);
            ui.painter().rect_stroke(
                icon_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, WIN98_DARK),
                egui::StrokeKind::Inside,
            );
            ui.painter().rect_filled(
                icon_rect.shrink(3.0),
                CornerRadius::ZERO,
                WIN98_BLUE_END,
            );

            ui.painter().text(
                egui::pos2(icon_rect.max.x + 6.0, bar_rect.center().y),
                egui::Align2::LEFT_CENTER,
                title,
                FontId::monospace(12.5),
                WIN98_LIGHT,
            );

            let btns_rect = bar_rect.shrink2(egui::vec2(3.0, 3.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(btns_rect), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if win98_caption_button(ui, 2).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if win98_caption_button(ui, 1).clicked() {
                        let is_max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                    }
                    if win98_caption_button(ui, 0).clicked() {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                });
            });
        });
}

// This says if the web pages use a light or a dark color scheme and it relies on the engine that shows the page.
#[derive(Clone, Copy, PartialEq)]
enum SiteTheme {
    Light,
    Dark,
}

impl SiteTheme {
    // This gives the other theme of the site.
    fn toggled(self) -> Self {
        match self {
            SiteTheme::Light => SiteTheme::Dark,
            SiteTheme::Dark => SiteTheme::Light,
        }
    }

    // This gives the short name shown on the theme button.
    fn label(self) -> &'static str {
        match self {
            SiteTheme::Light => "Light",
            SiteTheme::Dark => "Dark",
        }
    }

    // This gives the Blitz color scheme for the site and it relies on blitz_traits ColorScheme.
    fn color_scheme(self) -> ColorScheme {
        match self {
            SiteTheme::Light => ColorScheme::Light,
            SiteTheme::Dark => ColorScheme::Dark,
        }
    }

    // This gives the wry theme for the site.
    fn wry_theme(self) -> Theme {
        match self {
            SiteTheme::Light => Theme::Light,
            SiteTheme::Dark => Theme::Dark,
        }
    }
}

// This holds the selected browsing engine and it relies on wry WebView2 or the Blitz state.
enum Engine {
    WebView2 {
        webview: Option<WebView>,
        last_bounds: Option<(i32, i32, u32, u32)>,
        last_theme: Option<SiteTheme>,
    },
    Blitz(Box<BlitzState>),
}

type FetchResult = (u64, Result<(String, String), String>);

// This holds the state of the pure Rust engine and it relies on tokio, blitz_net and the vello renderer.
struct BlitzState {
    rt: tokio::runtime::Runtime,
    net: Arc<blitz_net::Provider>,
    tx: mpsc::Sender<FetchResult>,
    rx: mpsc::Receiver<FetchResult>,
    nav_id: u64,
    doc: Option<HtmlDocument>,
    renderer: VelloCpuImageRenderer,
    rgba: Vec<u8>,
    texture: Option<egui::TextureHandle>,
    last_viewport: (u32, u32, f32),
    needs_paint: bool,
    scheme: ColorScheme,
    status: Option<String>,
}

impl BlitzState {
    // This builds a Blitz state with its runtime and network provider and it relies on the tokio runtime and blitz_net.
    fn new(ctx: egui::Context) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let _guard = rt.enter();
        let waker_ctx = ctx.clone();
        let net = Arc::new(blitz_net::Provider::new(Some(Arc::new(move |_| {
            waker_ctx.request_repaint();
        }))));
        let (tx, rx) = mpsc::channel();
        Self {
            rt,
            net,
            tx,
            rx,
            nav_id: 0,
            doc: None,
            renderer: VelloCpuImageRenderer::new(1, 1),
            rgba: Vec::new(),
            texture: None,
            last_viewport: (0, 0, 0.0),
            needs_paint: false,
            scheme: ColorScheme::Light,
            status: None,
        }
    }

    // This fetches a page in the background and it relies on the blitz_net provider and the fetch channel.
    fn navigate(&mut self, url_str: &str, ctx: &egui::Context) {
        let Ok(url) = Url::parse(url_str) else {
            self.status = Some(format!("Invalid URL: {url_str}"));
            return;
        };
        self.nav_id += 1;
        let id = self.nav_id;
        let net = self.net.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.status = Some(format!("Loading {url}..."));

        self.rt.spawn(async move {
            let res = net
                .fetch_async(blitz_traits::net::Request::get(url))
                .await
                .map(|(final_url, bytes)| {
                    (final_url, String::from_utf8_lossy(bytes.as_ref()).into_owned())
                })
                .map_err(|err| format!("Failed to load page: {err:?}"));
            let _ = tx.send((id, res));
            ctx.request_repaint();
        });
    }

    // This paints the page into the panel and it relies on the Blitz document, the vello renderer and the egui texture.
    fn render(
        &mut self,
        ui: &mut egui::Ui,
        panel_rect: egui::Rect,
        nav_url: &mut Option<String>,
        site_theme: SiteTheme,
    ) {
        while let Ok((id, res)) = self.rx.try_recv() {
            if id != self.nav_id {
                continue;
            }
            match res {
                Ok((final_url, html)) => {
                    let _guard = self.rt.enter();
                    let doc = HtmlDocument::from_html(
                        &html,
                        DocumentConfig {
                            base_url: Some(final_url),
                            ua_stylesheets: vec![UserAgentStylesheet::default_sheet()],
                            net_provider: Some(self.net.clone()),
                            ..Default::default()
                        },
                    );
                    self.doc = Some(doc);
                    self.last_viewport = (0, 0, 0.0);
                    self.needs_paint = true;
                    self.status = None;
                }
                Err(err) => {
                    self.doc = None;
                    self.status = Some(err);
                }
            }
        }

        ui.painter()
            .rect_filled(panel_rect, CornerRadius::ZERO, WIN98_LIGHT);

        let scale = ui.ctx().pixels_per_point();
        let w = (panel_rect.width() * scale).round().max(1.0) as u32;
        let h = (panel_rect.height() * scale).round().max(1.0) as u32;

        if let Some(doc) = &mut self.doc {
            let _guard = self.rt.enter();
            if doc.poll(None) {
                self.needs_paint = true;
            }
            let scheme = site_theme.color_scheme();
            if self.last_viewport != (w, h, scale) || self.scheme != scheme {
                self.last_viewport = (w, h, scale);
                self.scheme = scheme;
                doc.inner_mut()
                    .set_viewport(Viewport::new(w, h, scale, scheme));
                self.renderer.resize(w, h);
                doc.poll(None);
                self.needs_paint = true;
            }

            let resp = ui.interact(
                panel_rect,
                ui.scope_id().with("blitz_view"),
                egui::Sense::click(),
            );
            if resp.hovered() {
                let delta_y = ui.input(|i| i.smooth_scroll_delta.y) as f64;
                if delta_y != 0.0 {
                    let mut scroll = doc.viewport_scroll();
                    scroll.y = (scroll.y - delta_y).max(0.0);
                    doc.set_viewport_scroll(scroll);
                    self.needs_paint = true;
                }
            }
            if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
                && let Some(hit) = doc.hit(pos.x - panel_rect.min.x, pos.y - panel_rect.min.y)
            {
                let mut cur = Some(hit.node_id);
                while let Some(node_id) = cur {
                    let Some(node) = doc.get_node(node_id) else {
                        break;
                    };
                    if node.element_data().is_some_and(|e| &*e.name.local == "a")
                        && let Some(href) = node.attr("href".into())
                        && let Ok(resolved) = doc.url().join(href)
                    {
                        *nav_url = Some(resolved.to_string());
                        break;
                    }
                    cur = node.parent;
                }
            }

            if self.needs_paint {
                self.needs_paint = false;
                doc.resolve(0.0);
                self.renderer.reset();
                self.renderer.render_to_vec(
                    |scene| paint_scene(scene, doc, scale as f64, w, h, 0, 0),
                    &mut self.rgba,
                );
                let img =
                    egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &self.rgba);
                let tex = self.texture.get_or_insert_with(|| {
                    ui.ctx()
                        .load_texture("blitz_page", img.clone(), egui::TextureOptions::NEAREST)
                });
                tex.set(img, egui::TextureOptions::NEAREST);
            }

            if let Some(tex) = &self.texture {
                ui.painter().image(
                    tex.id(),
                    panel_rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    WIN98_LIGHT,
                );
            }
        } else if let Some(status) = &self.status {
            ui.centered_and_justified(|ui| {
                ui.label(status);
            });
        }
    }
}

// This holds the whole browser window state and it relies on the selected engine.
struct Browser {
    url: String,
    engine: Option<Engine>,
    focus_bar_once: bool,
    site_theme: SiteTheme,
}

impl Default for Browser {
    // This starts with an empty address bar and it relies on the default page load.
    fn default() -> Self {
        Self {
            url: String::new(),
            engine: None,
            focus_bar_once: false,
            site_theme: SiteTheme::Light,
        }
    }
}

// This loads the typed address in the current engine and it relies on the engine variant.
impl Browser {
    fn navigate(&mut self, ctx: &egui::Context) {
        let target = self.url.trim();
        if target.is_empty() {
            return ;
        }
        let lower = target.to_ascii_lowercase();
        let normalized = if lower.starts_with("http://") || lower.starts_with("https://") {
            target.to_owned()
        } else {
            format!("https://{target}")
        };
        self.url = normalized.clone();

        match &mut self.engine {
            Some(Engine::WebView2 {
                webview: Some(wv), ..
            }) => {
                if let Err(err) = wv.load_url(&normalized) {
                    eprintln!("Navigation failed: {err}");
                }
            }
            Some(Engine::Blitz(blitz)) => blitz.navigate(&normalized, ctx),
            _ => {}
        }
    }

    // This opens the default page without typing it in the address bar and it relies on DEFAULT_URL.
    fn load_start_page(&mut self, ctx: &egui::Context) {
        if let Some(Engine::Blitz(blitz)) = &mut self.engine {
            blitz.navigate(DEFAULT_URL, ctx);
        }
    }

    // This draws the engine chooser dialog and it relies on win98_button and the bevel helpers.
    fn show_engine_chooser(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(WIN98_TEAL).inner_margin(Margin::same(3)))
            .show(ui, |ui| {
                let area = ui.max_rect();
                let dialog_size = egui::vec2(390.0, 210.0);
                let dialog_rect = egui::Rect::from_center_size(area.center(), dialog_size);

                ui.painter()
                    .rect_filled(dialog_rect, CornerRadius::ZERO, WIN98_BG);
                draw_bevel(ui.painter(), dialog_rect, false);

                let title_rect = egui::Rect::from_min_size(
                    dialog_rect.min + egui::vec2(3.0, 3.0),
                    egui::vec2(dialog_size.x - 6.0, 22.0),
                );
                draw_title_gradient(ui.painter(), title_rect);
                ui.painter().text(
                    title_rect.left_center() + egui::vec2(6.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    "Select available browsing engines",
                    FontId::monospace(12.5),
                    WIN98_LIGHT,
                );

                let body_rect = egui::Rect::from_min_max(
                    egui::pos2(dialog_rect.min.x + 14.0, title_rect.max.y + 12.0),
                    dialog_rect.max - egui::vec2(14.0, 12.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(body_rect), |ui| {
                    ui.label("Choose an engine to run:");
                    ui.add_space(10.0);
                    if win98_button(ui, "WebView2 (Edge / Chromium)").clicked() {
                        self.engine = Some(Engine::WebView2 {
                            webview: None,
                            last_bounds: None,
                            last_theme: None,
                        });
                        self.focus_bar_once = true;
                        self.load_start_page(ui.ctx());
                    }
                    ui.label("wry (WebView2)");
                    ui.add_space(10.0);
                    if win98_button(ui, "blitz (Pure Rust)").clicked() {
                        self.engine =
                            Some(Engine::Blitz(Box::new(BlitzState::new(ui.ctx().clone()))));
                        self.focus_bar_once = true;
                        self.load_start_page(ui.ctx());
                    }
                    ui.label("pure rust (DISCLAIMER, NO JAVASCRIPT)");
                });
            });
    }
}

// This lays out the title bar, the address bar and the page area and it relies on every draw helper and the selected engine.
impl eframe::App for Browser {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let window_rect = ui.max_rect();
        handle_edge_resize(ui, window_rect);

        let title = match &self.engine {
            None => "Virgo",
            Some(Engine::WebView2 { .. }) => "virgo the WebView2 based variant",
            Some(Engine::Blitz(_)) => "virgo the useless Blitz variant",
        };
        draw_win98_title_bar(ui, title);

        let fg = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            ui.scope_id().with("win98_outer_bevel"),
        ));
        draw_bevel(&fg, window_rect, false);

        if self.engine.is_none() {
            self.show_engine_chooser(ui);
            return;
        }

        let mut focus_address_bar = false;
        let mut trigger_nav = false;
        let mut toggle_site_theme = false;
        let site_theme = self.site_theme;

        let top_resp = egui::Panel::top("address_bar")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(WIN98_BG).inner_margin(Margin::same(5)))
            .show(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if win98_button(ui, "Go").clicked() {
                        trigger_nav = true;
                    }
                    let theme_label = format!("Theme: {}", site_theme.label());
                    if win98_button(ui, &theme_label).clicked() {
                        toggle_site_theme = true;
                    }
                    let mut enter = false;
                    let box_resp = egui::Frame::new()
                        .fill(WIN98_LIGHT)
                        .inner_margin(Margin::symmetric(5, 4))
                        .show(ui, |ui| {
                            let label_w = 56.0;
                            let edit_w = (ui.available_width() - label_w - 16.0).max(60.0);
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                let resp = ui.add_sized(
                                    [edit_w, ui.spacing().interact_size.y],
                                    egui::TextEdit::singleline(&mut self.url)
                                        .frame(egui::Frame::NONE)
                                        .hint_text("https://example.com"),
                                );
                                if std::mem::take(&mut self.focus_bar_once) {
                                    resp.request_focus();
                                }
                                focus_address_bar = resp.gained_focus()
                                    || resp.clicked()
                                    || (resp.hovered()
                                        && ui.input(|i| i.pointer.primary_pressed()));
                                enter = resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            });
                        })
                        .response;
                    draw_bevel(ui.painter(), box_resp.rect, true);
                    if enter {
                        trigger_nav = true;
                    }
                    ui.label("Address");
                });
            })
            .response;
        draw_bevel(ui.painter(), top_resp.rect.shrink2(egui::vec2(3.0, 0.0)), false);

        if toggle_site_theme {
            self.site_theme = self.site_theme.toggled();
            ui.ctx().request_repaint();
        }

        let mut link_nav = None;
        let content_rect = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(WIN98_BG).inner_margin(Margin::same(4)))
            .show(ui, |ui| {
                let outer = ui.max_rect();
                let inner = outer.shrink(2.0);
                if let Some(Engine::Blitz(blitz)) = &mut self.engine {
                    blitz.render(ui, inner, &mut link_nav, site_theme);
                } else {
                    ui.painter()
                        .rect_filled(inner, CornerRadius::ZERO, WIN98_LIGHT);
                }
                draw_bevel(ui.painter(), outer, true);
                inner
            })
            .inner;

        if let Some(next_url) = link_nav {
            self.url = next_url;
            trigger_nav = true;
        }
        if trigger_nav {
            self.navigate(ui.ctx());
        }

        let start_url = if self.url.trim().is_empty() {
            DEFAULT_URL.to_owned()
        } else {
            self.url.clone()
        };
        if let Some(Engine::WebView2 {
            webview,
            last_bounds,
            last_theme,
        }) = &mut self.engine
        {
            let scale = ui.ctx().pixels_per_point();
            let x = (content_rect.min.x * scale).round() as i32;
            let y = (content_rect.min.y * scale).round() as i32;
            let w = (content_rect.width() * scale).round().max(1.0) as u32;
            let h = (content_rect.height() * scale).round().max(1.0) as u32;
            let bounds = (x, y, w, h);

            let wry_rect = Rect {
                position: PhysicalPosition::new(x, y).into(),
                size: PhysicalSize::new(w, h).into(),
            };

            if let Some(wv) = webview {
                if focus_address_bar {
                    let _ = wv.focus_parent();
                }
                if *last_theme != Some(site_theme) {
                    *last_theme = Some(site_theme);
                    let _ = wv.set_theme(site_theme.wry_theme());
                }
                if *last_bounds != Some(bounds) {
                    *last_bounds = Some(bounds);
                    let _ = wv.set_bounds(wry_rect);
                }
            } else {
                match WebViewBuilder::new()
                    .with_theme(site_theme.wry_theme())
                    .with_url(start_url)
                    .with_focused(false)
                    .with_bounds(wry_rect)
                    .build_as_child(frame)
                {
                    Ok(wv) => {
                        *last_bounds = Some(bounds);
                        *last_theme = Some(site_theme);
                        *webview = Some(wv);
                    }
                    Err(err) => eprintln!("Failed to create webview: {err}"),
                }
            }
        }
    }
}

// This starts the app window and it relies on apply_win98_style.
fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_inner_size([1024.0, 720.0])
            .with_min_inner_size([360.0, 240.0]),
        ..Default::default()
    };
    eframe::run_native(
        "virgo",
        options,
        Box::new(|cc| {
            apply_win98_style(&cc.egui_ctx);
            Ok(Box::<Browser>::default())
        }),
    )
}
