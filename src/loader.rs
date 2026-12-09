use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;

use exif::{In, Reader as ExifReader, Tag};
use image::DynamicImage;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LoadError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Image decode error: {0}")]
    Decode(#[from] image::ImageError),
}

#[derive(Debug, Clone, Default)]
pub struct ExifMetadata {
    pub camera_model: Option<String>,
    pub focal_length: Option<String>,
    pub f_number: Option<String>,
    pub exposure_time: Option<String>,
    pub iso: Option<String>,
    pub date_time: Option<String>,
    pub orientation: u32,
}

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub file_size: u64,
    pub exif: ExifMetadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Backward,
}

#[derive(Debug)]
pub enum LoaderEvent {
    Loaded {
        path: PathBuf,
        result: Result<Arc<DecodedImage>, String>,
    },
}

struct LoadRequest {
    path: PathBuf,
    generation: u64,
}

struct SharedQueue {
    queue: Mutex<VecDeque<LoadRequest>>,
    active_paths: Mutex<HashSet<PathBuf>>,
    cvar: Condvar,
    shutdown: Mutex<bool>,
}

pub struct ImageLoader {
    cache: HashMap<PathBuf, Arc<DecodedImage>>,
    failed: HashMap<PathBuf, String>,
    shared: Arc<SharedQueue>,
    generation: Arc<AtomicU64>,
    event_rx: mpsc::Receiver<LoaderEvent>,
    workers: Vec<thread::JoinHandle<()>>,
    max_cache_size: usize,
}

impl ImageLoader {
    pub fn new(num_workers: usize, wake_cb: Option<Box<dyn Fn() + Send + Sync>>) -> Self {
        let (event_tx, event_rx) = mpsc::channel();
        let shared = Arc::new(SharedQueue {
            queue: Mutex::new(VecDeque::new()),
            active_paths: Mutex::new(HashSet::new()),
            cvar: Condvar::new(),
            shutdown: Mutex::new(false),
        });
        let generation = Arc::new(AtomicU64::new(0));
        let wake_cb: Option<Arc<dyn Fn() + Send + Sync>> = wake_cb.map(Arc::from);

        let mut workers = Vec::with_capacity(num_workers);
        for _ in 0..num_workers.max(1) {
            let shared_cl = Arc::clone(&shared);
            let gen_cl = Arc::clone(&generation);
            let tx_cl = event_tx.clone();
            let wake_cl = wake_cb.clone();

            let handle = thread::spawn(move || loop {
                let req = {
                    let mut q = match shared_cl.queue.lock() {
                        Ok(g) => g,
                        Err(e) => e.into_inner(),
                    };
                    loop {
                        let is_shutdown = match shared_cl.shutdown.lock() {
                            Ok(g) => *g,
                            Err(e) => *e.into_inner(),
                        };
                        if is_shutdown {
                            return;
                        }
                        if let Some(r) = q.pop_front() {
                            break r;
                        }
                        q = match shared_cl.cvar.wait(q) {
                            Ok(g) => g,
                            Err(e) => e.into_inner(),
                        };
                    }
                };

                // Skip stale requests if a newer navigation generation is active
                let current_gen = gen_cl.load(Ordering::Relaxed);
                if req.generation + 2 < current_gen {
                    if let Ok(mut active) = shared_cl.active_paths.lock() {
                        active.remove(&req.path);
                    }
                    continue;
                }

                let res = decode_image(&req.path)
                    .map(Arc::new)
                    .map_err(|e| e.to_string());

                if let Ok(mut active) = shared_cl.active_paths.lock() {
                    active.remove(&req.path);
                }

                let _ = tx_cl.send(LoaderEvent::Loaded {
                    path: req.path,
                    result: res,
                });
                if let Some(ref wake) = wake_cl {
                    wake();
                }
            });
            workers.push(handle);
        }

        Self {
            cache: HashMap::new(),
            failed: HashMap::new(),
            shared,
            generation,
            event_rx,
            workers,
            max_cache_size: 7,
        }
    }

    pub fn poll_events(&mut self) -> Vec<PathBuf> {
        let mut updated = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                LoaderEvent::Loaded { path, result } => {
                    match result {
                        Ok(img) => {
                            self.failed.remove(&path);
                            self.cache.insert(path.clone(), img);
                        }
                        Err(err) => {
                            self.failed.insert(path.clone(), err);
                        }
                    }
                    updated.push(path);
                }
            }
        }
        updated
    }

    pub fn get(&self, path: &Path) -> Option<Arc<DecodedImage>> {
        self.cache.get(path).cloned()
    }

    pub fn get_error(&self, path: &Path) -> Option<&str> {
        self.failed.get(path).map(|s| s.as_str())
    }

    /// Update the sliding window [N-2 .. N+2] around `current_idx` and schedule prefetching.
    pub fn update_window(&mut self, paths: &[PathBuf], current_idx: usize, dir: Direction) {
        if paths.is_empty() {
            return;
        }

        let gen = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let len = paths.len();

        // Build priority order: current first, then directional neighbors
        let mut window_indices = Vec::with_capacity(5);
        window_indices.push(current_idx);

        match dir {
            Direction::Forward => {
                if current_idx + 1 < len {
                    window_indices.push(current_idx + 1);
                }
                if current_idx + 2 < len {
                    window_indices.push(current_idx + 2);
                }
                if current_idx >= 1 {
                    window_indices.push(current_idx - 1);
                }
                if current_idx >= 2 {
                    window_indices.push(current_idx - 2);
                }
            }
            Direction::Backward => {
                if current_idx >= 1 {
                    window_indices.push(current_idx - 1);
                }
                if current_idx >= 2 {
                    window_indices.push(current_idx - 2);
                }
                if current_idx + 1 < len {
                    window_indices.push(current_idx + 1);
                }
                if current_idx + 2 < len {
                    window_indices.push(current_idx + 2);
                }
            }
        }

        let window_set: HashSet<PathBuf> = window_indices
            .iter()
            .map(|&i| paths[i].clone())
            .collect();

        // Evict entries outside the sliding window if cache exceeds max_cache_size
        if self.cache.len() > self.max_cache_size {
            self.cache.retain(|k, _| window_set.contains(k));
        }

        // Enqueue missing paths in priority order
        let mut q = match self.shared.queue.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        let mut active = match self.shared.active_paths.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };

        // Clear stale queued items that are no longer in the window
        q.retain(|req| window_set.contains(&req.path));

        for &idx in &window_indices {
            let p = &paths[idx];
            if !self.cache.contains_key(p) && !self.failed.contains_key(p) && !active.contains(p) {
                active.insert(p.clone());
                q.push_back(LoadRequest {
                    path: p.clone(),
                    generation: gen,
                });
            }
        }

        self.shared.cvar.notify_all();
    }

    pub fn invalidate(&mut self, path: &Path) {
        self.cache.remove(path);
        self.failed.remove(path);
    }
}

impl Drop for ImageLoader {
    fn drop(&mut self) {
        if let Ok(mut s) = self.shared.shutdown.lock() {
            *s = true;
        }
        self.shared.cvar.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

fn decode_image(path: &Path) -> Result<DecodedImage, LoadError> {
    let file_size = std::fs::metadata(path)?.len();
    let exif = read_exif(path);

    let img = image::open(path)?;
    let oriented = apply_exif_orientation(img, exif.orientation);
    let rgba_img = oriented.to_rgba8();
    let (width, height) = rgba_img.dimensions();

    Ok(DecodedImage {
        width,
        height,
        rgba: rgba_img.into_raw(),
        file_size,
        exif,
    })
}

fn read_exif(path: &Path) -> ExifMetadata {
    let mut meta = ExifMetadata {
        orientation: 1,
        ..Default::default()
    };

    let Ok(file) = File::open(path) else {
        return meta;
    };
    let mut reader = BufReader::new(file);
    let Ok(exif_data) = ExifReader::new().read_from_container(&mut reader) else {
        return meta;
    };

    if let Some(field) = exif_data.get_field(Tag::Orientation, In::PRIMARY) {
        if let Some(val) = field.value.get_uint(0) {
            meta.orientation = val;
        }
    }
    if let Some(field) = exif_data.get_field(Tag::Model, In::PRIMARY) {
        meta.camera_model = Some(field.display_value().to_string().trim_matches('"').to_string());
    }
    if let Some(field) = exif_data.get_field(Tag::FocalLength, In::PRIMARY) {
        meta.focal_length = Some(field.display_value().with_unit(&exif_data).to_string());
    }
    if let Some(field) = exif_data.get_field(Tag::FNumber, In::PRIMARY) {
        meta.f_number = Some(field.display_value().with_unit(&exif_data).to_string());
    }
    if let Some(field) = exif_data.get_field(Tag::ExposureTime, In::PRIMARY) {
        meta.exposure_time = Some(field.display_value().with_unit(&exif_data).to_string());
    }
    if let Some(field) = exif_data.get_field(Tag::PhotographicSensitivity, In::PRIMARY) {
        meta.iso = Some(format!("ISO {}", field.display_value()));
    }
    if let Some(field) = exif_data.get_field(Tag::DateTimeOriginal, In::PRIMARY) {
        meta.date_time = Some(field.display_value().to_string());
    }

    meta
}

fn apply_exif_orientation(img: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}
