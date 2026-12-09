mod app;
mod loader;
mod transform;
mod ui;

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context, Result};
use clap::Parser;
use fast_image_resize::Resizer;
use softbuffer::Surface;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::app::App;
use crate::loader::ImageLoader;

#[derive(Parser, Debug)]
#[command(name = "imgkey", version, about = "Zero-bloat, Vim-modal image viewer")]
struct Cli {
    /// Image file or directory to open
    #[arg(default_value = ".")]
    path: PathBuf,
}

#[derive(Debug, Clone, Copy)]
enum UserEvent {
    ImageLoaded,
}

fn is_supported_image(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "tiff" | "tif"
    )
}

fn collect_images(target: &Path) -> Result<(Vec<PathBuf>, usize)> {
    let canonical = target
        .canonicalize()
        .with_context(|| format!("Failed to resolve path: {}", target.display()))?;

    let (dir, selected_file) = if canonical.is_file() {
        let parent = canonical
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        (parent, Some(canonical))
    } else {
        (canonical, None)
    };

    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
        .with_context(|| format!("Failed to read directory: {}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_supported_image(p))
        .collect();

    paths.sort_by(|a, b| {
        let na = a.file_name().map(|s| s.to_string_lossy()).unwrap_or_default();
        let nb = b.file_name().map(|s| s.to_string_lossy()).unwrap_or_default();
        natord::compare(&na, &nb)
    });

    let start_idx = selected_file
        .and_then(|sel| paths.iter().position(|p| p == &sel))
        .unwrap_or(0);

    Ok((paths, start_idx))
}

struct ImgKeyHandler {
    app: App,
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    resizer: Resizer,
    dragging: bool,
    last_cursor_pos: Option<(f64, f64)>,
}

impl ImgKeyHandler {
    fn new(app: App) -> Self {
        Self {
            app,
            window: None,
            surface: None,
            resizer: Resizer::new(),
            dragging: false,
            last_cursor_pos: None,
        }
    }

    fn request_redraw(&self) {
        if let Some(ref win) = self.window {
            win.request_redraw();
        }
    }
}

impl ApplicationHandler<UserEvent> for ImgKeyHandler {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title("imgkey")
            .with_inner_size(winit::dpi::LogicalSize::new(1280, 800));
        let Ok(win) = event_loop.create_window(attrs) else {
            event_loop.exit();
            return;
        };
        let win = Rc::new(win);
        let Ok(ctx) = softbuffer::Context::new(win.clone()) else {
            event_loop.exit();
            return;
        };
        let Ok(surface) = Surface::new(&ctx, win.clone()) else {
            event_loop.exit();
            return;
        };
        self.window = Some(win);
        self.surface = Some(surface);
        self.request_redraw();
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::ImageLoaded => {
                let updated = self.app.loader.poll_events();
                if !updated.is_empty() {
                    self.request_redraw();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Resized(_) => {
                self.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    let changed = self
                        .app
                        .handle_key(&event.logical_key, winit::keyboard::ModifiersState::empty());
                    if self.app.should_quit {
                        event_loop.exit();
                        return;
                    }
                    if changed {
                        self.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if button == MouseButton::Left {
                    self.dragging = state == ElementState::Pressed;
                    if !self.dragging {
                        self.last_cursor_pos = None;
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.dragging {
                    if let Some((lx, ly)) = self.last_cursor_pos {
                        let dx = (position.x - lx) as f32;
                        let dy = (position.y - ly) as f32;
                        self.app.transform.pan_x += dx;
                        self.app.transform.pan_y += dy;
                        self.request_redraw();
                    }
                    self.last_cursor_pos = Some((position.x, position.y));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(pos) => pos.y as f32 / 20.0,
                };
                if dy.abs() > 0.01 {
                    if self.app.transform.fit_mode {
                        self.app.transform.fit_mode = false;
                        self.app.transform.zoom = 1.0;
                    }
                    let factor = if dy > 0.0 { 1.12 } else { 0.89 };
                    self.app.transform.zoom =
                        (self.app.transform.zoom * factor).clamp(0.05, 32.0);
                    self.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                let Some(ref win) = self.window else { return };
                let Some(ref mut surface) = self.surface else { return };
                let size = win.inner_size();
                let (Some(w), Some(h)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                else {
                    return;
                };
                if surface.resize(w, h).is_err() {
                    return;
                }
                if let Ok(mut buffer) = surface.buffer_mut() {
                    ui::render_frame(&self.app, w.get(), h.get(), &mut buffer, &mut self.resizer);
                    let _ = buffer.present();
                }
            }
            _ => {}
        }
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let (paths, start_idx) = collect_images(&cli.path)?;

    let event_loop: EventLoop<UserEvent> = EventLoop::with_user_event().build()?;
    let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();

    let loader = ImageLoader::new(
        3,
        Some(Box::new(move || {
            let _ = proxy.send_event(UserEvent::ImageLoaded);
        })),
    );

    let app = App::new(paths, start_idx, loader);
    let mut handler = ImgKeyHandler::new(app);
    event_loop.run_app(&mut handler)?;

    Ok(())
}
