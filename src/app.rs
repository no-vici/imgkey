use std::collections::HashSet;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::loader::{DecodedImage, Direction, ImageLoader};
use crate::transform::ViewTransform;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Filter,
    ConfirmDelete,
}

pub struct App {
    pub all_paths: Vec<PathBuf>,
    pub filtered_indices: Vec<usize>,
    pub cursor: usize,
    pub marked: HashSet<PathBuf>,
    pub mode: Mode,
    pub filter_query: String,
    pub show_info: bool,
    pub status_message: Option<String>,
    pub transform: ViewTransform,
    pub loader: ImageLoader,
    pub last_dir: Direction,
    pub should_quit: bool,
    matcher: Matcher,
}

impl App {
    pub fn new(paths: Vec<PathBuf>, start_idx: usize, loader: ImageLoader) -> Self {
        let filtered_indices: Vec<usize> = (0..paths.len()).collect();
        let cursor = start_idx.min(filtered_indices.len().saturating_sub(1));
        let mut app = Self {
            all_paths: paths,
            filtered_indices,
            cursor,
            marked: HashSet::new(),
            mode: Mode::Normal,
            filter_query: String::new(),
            show_info: false,
            status_message: None,
            transform: ViewTransform::default(),
            loader,
            last_dir: Direction::Forward,
            should_quit: false,
            matcher: Matcher::new(Config::DEFAULT),
        };
        app.sync_loader();
        app
    }

    pub fn current_path(&self) -> Option<&PathBuf> {
        self.filtered_indices
            .get(self.cursor)
            .and_then(|&idx| self.all_paths.get(idx))
    }

    pub fn current_image(&self) -> Option<Arc<DecodedImage>> {
        self.current_path().and_then(|p| self.loader.get(p))
    }

    pub fn current_error(&self) -> Option<&str> {
        self.current_path().and_then(|p| self.loader.get_error(p))
    }

    pub fn sync_loader(&mut self) {
        let active_paths: Vec<PathBuf> = self
            .filtered_indices
            .iter()
            .filter_map(|&i| self.all_paths.get(i).cloned())
            .collect();
        self.loader
            .update_window(&active_paths, self.cursor, self.last_dir);
    }

    pub fn handle_key(&mut self, key: &Key, modifiers: ModifiersState) -> bool {
        match self.mode {
            Mode::Filter => self.handle_filter_key(key),
            Mode::ConfirmDelete => self.handle_confirm_delete_key(key),
            Mode::Normal => self.handle_normal_key(key, modifiers),
        }
    }

    fn handle_filter_key(&mut self, key: &Key) -> bool {
        match key {
            Key::Named(NamedKey::Escape) => {
                self.mode = Mode::Normal;
                self.filter_query.clear();
                self.apply_filter();
                true
            }
            Key::Named(NamedKey::Enter) => {
                self.mode = Mode::Normal;
                true
            }
            Key::Named(NamedKey::Backspace) => {
                self.filter_query.pop();
                self.apply_filter();
                true
            }
            Key::Character(s) => {
                self.filter_query.push_str(s.as_str());
                self.apply_filter();
                true
            }
            _ => false,
        }
    }

    fn handle_confirm_delete_key(&mut self, key: &Key) -> bool {
        match key {
            Key::Character(s) if s.as_str() == "y" || s.as_str() == "Y" => {
                self.delete_current();
                self.mode = Mode::Normal;
                true
            }
            _ => {
                self.mode = Mode::Normal;
                self.status_message = Some("Delete cancelled".to_string());
                true
            }
        }
    }

    fn handle_normal_key(&mut self, key: &Key, _modifiers: ModifiersState) -> bool {
        self.status_message = None;

        match key {
            Key::Character(s) => match s.as_str() {
                "q" => {
                    self.should_quit = true;
                    true
                }
                "l" | "j" => self.step(1),
                "h" | "k" => self.step(-1),
                "g" => self.jump_to(0),
                "G" => {
                    let last = self.filtered_indices.len().saturating_sub(1);
                    self.jump_to(last)
                }
                "n" | "]" => self.step(10),
                "p" | "[" => self.step(-10),
                "+" | "=" => {
                    self.zoom_by(1.25);
                    true
                }
                "-" => {
                    self.zoom_by(0.8);
                    true
                }
                "0" | "f" => {
                    self.transform.reset_fit();
                    true
                }
                "1" | "z" => {
                    self.transform.set_one_to_one();
                    true
                }
                "H" => {
                    self.transform.pan_x += 40.0;
                    true
                }
                "L" => {
                    self.transform.pan_x -= 40.0;
                    true
                }
                "K" => {
                    self.transform.pan_y += 40.0;
                    true
                }
                "J" => {
                    self.transform.pan_y -= 40.0;
                    true
                }
                "r" => {
                    self.transform.rotation = self.transform.rotation.cw();
                    true
                }
                "R" => {
                    self.transform.rotation = self.transform.rotation.ccw();
                    true
                }
                "i" => {
                    self.show_info = !self.show_info;
                    true
                }
                "/" => {
                    self.mode = Mode::Filter;
                    self.filter_query.clear();
                    true
                }
                "m" => {
                    if let Some(p) = self.current_path().cloned() {
                        if self.marked.contains(&p) {
                            self.marked.remove(&p);
                        } else {
                            self.marked.insert(p);
                        }
                    }
                    true
                }
                "d" => {
                    if self.current_path().is_some() {
                        self.mode = Mode::ConfirmDelete;
                    }
                    true
                }
                "y" => {
                    self.yank_current_path();
                    true
                }
                _ => false,
            },
            Key::Named(NamedKey::Escape) => {
                self.should_quit = true;
                true
            }
            Key::Named(NamedKey::Space) | Key::Named(NamedKey::ArrowRight) => self.step(1),
            Key::Named(NamedKey::Backspace) | Key::Named(NamedKey::ArrowLeft) => self.step(-1),
            _ => false,
        }
    }

    fn step(&mut self, delta: isize) -> bool {
        if self.filtered_indices.is_empty() {
            return false;
        }
        self.last_dir = if delta >= 0 {
            Direction::Forward
        } else {
            Direction::Backward
        };
        let len = self.filtered_indices.len() as isize;
        let next = (self.cursor as isize + delta).clamp(0, len - 1) as usize;
        if next != self.cursor {
            self.cursor = next;
            self.transform = ViewTransform::default();
            self.sync_loader();
            true
        } else {
            false
        }
    }

    fn jump_to(&mut self, idx: usize) -> bool {
        if self.filtered_indices.is_empty() {
            return false;
        }
        let target = idx.min(self.filtered_indices.len() - 1);
        if target != self.cursor {
            self.last_dir = if target > self.cursor {
                Direction::Forward
            } else {
                Direction::Backward
            };
            self.cursor = target;
            self.transform = ViewTransform::default();
            self.sync_loader();
            true
        } else {
            false
        }
    }

    fn zoom_by(&mut self, factor: f32) {
        if self.transform.fit_mode {
            self.transform.fit_mode = false;
            self.transform.zoom = 1.0;
        }
        self.transform.zoom = (self.transform.zoom * factor).clamp(0.05, 32.0);
    }

    fn apply_filter(&mut self) {
        if self.filter_query.is_empty() {
            self.filtered_indices = (0..self.all_paths.len()).collect();
        } else {
            let pattern = Pattern::parse(
                &self.filter_query,
                CaseMatching::Ignore,
                Normalization::Smart,
            );
            let mut buf = Vec::new();
            let mut scored: Vec<(u32, usize)> = self
                .all_paths
                .iter()
                .enumerate()
                .filter_map(|(idx, p)| {
                    let name = p.file_name()?.to_string_lossy();
                    let hay = Utf32Str::new(name.as_ref(), &mut buf);
                    pattern.score(hay, &mut self.matcher).map(|s| (s, idx))
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0));
            self.filtered_indices = scored.into_iter().map(|(_, i)| i).collect();
        }
        self.cursor = 0;
        self.transform = ViewTransform::default();
        self.sync_loader();
    }

    fn delete_current(&mut self) {
        let Some(path) = self.current_path().cloned() else {
            return;
        };
        // Try gio trash / trash-put first, fallback to std::fs::remove_file
        let trashed = Command::new("gio")
            .args(["trash", &path.to_string_lossy()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        let ok = if trashed {
            true
        } else {
            std::fs::remove_file(&path).is_ok()
        };

        if ok {
            self.loader.invalidate(&path);
            self.marked.remove(&path);
            if let Some(orig_idx) = self.filtered_indices.get(self.cursor).copied() {
                self.all_paths.remove(orig_idx);
                self.apply_filter();
            }
            self.status_message = Some("Deleted".to_string());
        } else {
            self.status_message = Some("Failed to delete file".to_string());
        }
    }

    fn yank_current_path(&mut self) {
        let Some(path) = self.current_path() else {
            return;
        };
        let text = path.to_string_lossy().to_string();
        let copied = try_clipboard(&text);
        if copied {
            self.status_message = Some(format!("Yanked: {}", text));
        } else {
            self.status_message = Some("Clipboard tool (wl-copy/xclip) not found".to_string());
        }
    }
}

fn try_clipboard(text: &str) -> bool {
    for (cmd, args) in [
        ("wl-copy", &[][..]),
        ("xclip", &["-selection", "clipboard"][..]),
        ("xsel", &["--clipboard", "--input"][..]),
    ] {
        if let Ok(mut child) = Command::new(cmd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                let _ = stdin.write_all(text.as_bytes());
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return true;
                }
            }
        }
    }
    false
}
