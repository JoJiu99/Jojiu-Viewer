//! Pyramid Mipmap + Viewport Tile LRU Cache with FileStamp Concurrency Guard.
//!
//! Solves V1's biggest cache flaw: huge lossless images (>256 MB) are no longer skipped;
//! instead, both screen-sized pyramid levels and on-demand 100% ROI tiles are cached cleanly.

use crate::pixel::{FrameImage, RectU32};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

/// Unified 4-pool memory ledger (O1 / O12 / K4):
/// tracks CPU decode cache, GPU display textures, thumbnail textures, and active mmap bytes
/// under one shared budget so UI telemetry matches real process memory.
#[derive(Debug, Clone, Copy, Default)]
pub struct MemoryBudgetSnapshot {
    pub cpu_cache_bytes: usize,
    pub gpu_texture_bytes: usize,
    pub thumb_bytes: usize,
    pub mmap_bytes: usize,
    pub limit_bytes: usize,
}

impl MemoryBudgetSnapshot {
    pub fn total_bytes(&self) -> usize {
        self.cpu_cache_bytes
            .saturating_add(self.gpu_texture_bytes)
            .saturating_add(self.thumb_bytes)
            .saturating_add(self.mmap_bytes)
    }
}

pub struct MemoryBudget {
    cpu_cache_bytes: AtomicUsize,
    gpu_texture_bytes: AtomicUsize,
    thumb_bytes: AtomicUsize,
    mmap_bytes: AtomicUsize,
    limit_bytes: AtomicUsize,
}

impl MemoryBudget {
    pub fn new(limit_mb: usize) -> Self {
        Self {
            cpu_cache_bytes: AtomicUsize::new(0),
            gpu_texture_bytes: AtomicUsize::new(0),
            thumb_bytes: AtomicUsize::new(0),
            mmap_bytes: AtomicUsize::new(0),
            limit_bytes: AtomicUsize::new(limit_mb.max(64) * 1024 * 1024),
        }
    }

    pub fn set_limit_mb(&self, limit_mb: usize) {
        self.limit_bytes
            .store(limit_mb.max(64) * 1024 * 1024, Ordering::Relaxed);
    }

    pub fn set_cpu_cache_bytes(&self, bytes: usize) {
        self.cpu_cache_bytes.store(bytes, Ordering::Relaxed);
    }

    pub fn set_gpu_texture_bytes(&self, bytes: usize) {
        self.gpu_texture_bytes.store(bytes, Ordering::Relaxed);
    }

    pub fn set_thumb_bytes(&self, bytes: usize) {
        self.thumb_bytes.store(bytes, Ordering::Relaxed);
    }

    pub fn add_mmap_bytes(&self, bytes: usize) {
        self.mmap_bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn sub_mmap_bytes(&self, bytes: usize) {
        let mut cur = self.mmap_bytes.load(Ordering::Relaxed);
        while let Err(next) = self.mmap_bytes.compare_exchange_weak(
            cur,
            cur.saturating_sub(bytes),
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            cur = next;
        }
    }

    pub fn snapshot(&self) -> MemoryBudgetSnapshot {
        MemoryBudgetSnapshot {
            cpu_cache_bytes: self.cpu_cache_bytes.load(Ordering::Relaxed),
            gpu_texture_bytes: self.gpu_texture_bytes.load(Ordering::Relaxed),
            thumb_bytes: self.thumb_bytes.load(Ordering::Relaxed),
            mmap_bytes: self.mmap_bytes.load(Ordering::Relaxed),
            limit_bytes: self.limit_bytes.load(Ordering::Relaxed),
        }
    }

    /// True when total tracked usage exceeds 85% of the unified budget.
    pub fn is_under_pressure(&self) -> bool {
        let snap = self.snapshot();
        snap.total_bytes() >= (snap.limit_bytes * 85) / 100
    }
}

static GLOBAL_BUDGET: std::sync::OnceLock<Arc<MemoryBudget>> = std::sync::OnceLock::new();

/// Process-wide unified memory budget shared by `jojiu_codec`, `jojiu_core`, and `Jojiu_UI`.
pub fn global_memory_budget() -> Arc<MemoryBudget> {
    Arc::clone(GLOBAL_BUDGET.get_or_init(|| Arc::new(MemoryBudget::new(160))))
}

#[derive(Hash, PartialEq, Eq, Clone, Debug)]
pub struct FileStamp {
    pub file_len: u64,
    pub modified_ns: u128,
    pub identity_token: u64,
}

impl FileStamp {
    pub fn capture(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let modified_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
        let identity_token = {
            use std::os::windows::fs::MetadataExt;
            meta.creation_time()
        };
        #[cfg(target_os = "macos")]
        let identity_token = {
            use std::os::unix::fs::MetadataExt;
            meta.ino() ^ meta.dev().rotate_left(17)
        };

        Some(Self {
            file_len: meta.len(),
            modified_ns,
            identity_token,
        })
    }
}

#[derive(Hash, PartialEq, Eq, Clone, Debug)]
pub struct TileKey {
    pub path: PathBuf,
    pub stamp: FileStamp,
    /// `None` = full frame or pyramid overview; `Some(rect)` = 100% lossless ROI tile.
    pub roi: Option<RectU32>,
    /// Target max edge (`0` = native full resolution).
    pub max_edge: u32,
}

struct LruNode {
    key: TileKey,
    frame: Arc<FrameImage>,
    bytes: usize,
    prev: Option<usize>,
    next: Option<usize>,
}

struct CacheInner {
    max_bytes: usize,
    used_bytes: usize,
    map: HashMap<TileKey, usize>,
    nodes: Vec<Option<LruNode>>,
    free_list: Vec<usize>,
    /// Least recently used node (eviction head).
    head: Option<usize>,
    /// Most recently used node (insertion tail).
    tail: Option<usize>,
}

impl CacheInner {
    fn unlink(&mut self, idx: usize) {
        let (prev, next) = {
            let node = self.nodes[idx].as_ref().unwrap();
            (node.prev, node.next)
        };
        if let Some(p) = prev {
            self.nodes[p].as_mut().unwrap().next = next;
        } else {
            self.head = next;
        }
        if let Some(n) = next {
            self.nodes[n].as_mut().unwrap().prev = prev;
        } else {
            self.tail = prev;
        }
        let node = self.nodes[idx].as_mut().unwrap();
        node.prev = None;
        node.next = None;
    }

    fn push_tail(&mut self, idx: usize) {
        let old_tail = self.tail;
        {
            let node = self.nodes[idx].as_mut().unwrap();
            node.prev = old_tail;
            node.next = None;
        }
        if let Some(t) = old_tail {
            self.nodes[t].as_mut().unwrap().next = Some(idx);
        } else {
            self.head = Some(idx);
        }
        self.tail = Some(idx);
    }

    fn remove_node(&mut self, idx: usize) -> Option<LruNode> {
        self.unlink(idx);
        let node = self.nodes[idx].take();
        self.free_list.push(idx);
        node
    }
}

pub struct PyramidTileCache {
    inner: Mutex<CacheInner>,
    budget: Arc<MemoryBudget>,
}

impl PyramidTileCache {
    pub fn new(max_mb: usize) -> Self {
        Self::with_budget(max_mb, global_memory_budget())
    }

    pub fn with_budget(max_mb: usize, budget: Arc<MemoryBudget>) -> Self {
        let max_bytes = max_mb.max(32) * 1024 * 1024;
        Self {
            inner: Mutex::new(CacheInner {
                max_bytes,
                used_bytes: 0,
                map: HashMap::new(),
                nodes: Vec::new(),
                free_list: Vec::new(),
                head: None,
                tail: None,
            }),
            budget,
        }
    }

    pub fn set_budget_mb(&self, max_mb: usize) {
        let mut inner = self.inner.lock().unwrap();
        inner.max_bytes = max_mb.max(32) * 1024 * 1024;
        Self::evict(&mut inner);
        self.budget.set_cpu_cache_bytes(inner.used_bytes);
    }

    pub fn used_bytes(&self) -> usize {
        self.inner.lock().unwrap().used_bytes
    }

    pub fn max_bytes(&self) -> usize {
        self.inner.lock().unwrap().max_bytes
    }

    pub fn clear(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.map.clear();
        inner.nodes.clear();
        inner.free_list.clear();
        inner.head = None;
        inner.tail = None;
        inner.used_bytes = 0;
        self.budget.set_cpu_cache_bytes(0);
    }

    /// O(1) LRU lookup and promotion to MRU tail.
    pub fn get(&self, key: &TileKey) -> Option<Arc<FrameImage>> {
        let mut inner = self.inner.lock().unwrap();
        let idx = *inner.map.get(key)?;
        if inner.tail != Some(idx) {
            inner.unlink(idx);
            inner.push_tail(idx);
        }
        inner.nodes[idx].as_ref().map(|n| Arc::clone(&n.frame))
    }

    /// O(1) LRU insertion and eviction.
    pub fn insert(&self, key: TileKey, frame: Arc<FrameImage>) {
        let bytes = frame.byte_size();
        let mut inner = self.inner.lock().unwrap();
        if bytes > inner.max_bytes {
            return;
        }
        if let Some(old_idx) = inner.map.remove(&key) {
            if let Some(old_node) = inner.remove_node(old_idx) {
                inner.used_bytes = inner.used_bytes.saturating_sub(old_node.bytes);
            }
        }
        let node = LruNode {
            key: key.clone(),
            frame,
            bytes,
            prev: None,
            next: None,
        };
        let idx = if let Some(free_idx) = inner.free_list.pop() {
            inner.nodes[free_idx] = Some(node);
            free_idx
        } else {
            let new_idx = inner.nodes.len();
            inner.nodes.push(Some(node));
            new_idx
        };
        inner.map.insert(key, idx);
        inner.push_tail(idx);
        inner.used_bytes += bytes;
        Self::evict(&mut inner);
        self.budget.set_cpu_cache_bytes(inner.used_bytes);
    }

    fn evict(inner: &mut CacheInner) {
        while inner.used_bytes > inner.max_bytes {
            let Some(oldest_idx) = inner.head else {
                inner.used_bytes = 0;
                break;
            };
            if let Some(node) = inner.remove_node(oldest_idx) {
                inner.map.remove(&node.key);
                inner.used_bytes = inner.used_bytes.saturating_sub(node.bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::{ColorSpaceTag, FrameMetrics, PixelBuffer};

    fn dummy_frame(w: u32, h: u32) -> Arc<FrameImage> {
        Arc::new(FrameImage {
            width: w,
            height: h,
            full_width: w,
            full_height: h,
            pixels: PixelBuffer::Rgba8(vec![0u8; (w as usize) * (h as usize) * 4]),
            color_space: ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: FrameMetrics::default(),
        })
    }

    fn dummy_key(name: &str) -> TileKey {
        TileKey {
            path: PathBuf::from(name),
            stamp: FileStamp {
                file_len: 100,
                modified_ns: 1,
                identity_token: 1,
            },
            roi: None,
            max_edge: 0,
        }
    }

    #[test]
    fn o1_lru_evicts_least_recently_used_and_updates_budget() {
        let budget = Arc::new(MemoryBudget::new(64));
        let cache = PyramidTileCache::with_budget(32, Arc::clone(&budget));
        // Each 2048x2048 RGBA8 frame is 16 MB; max is 32 MB (2 frames).
        let k1 = dummy_key("a.png");
        let k2 = dummy_key("b.png");
        let k3 = dummy_key("c.png");
        cache.insert(k1.clone(), dummy_frame(2048, 2048));
        cache.insert(k2.clone(), dummy_frame(2048, 2048));
        assert_eq!(budget.snapshot().cpu_cache_bytes, 32 * 1024 * 1024);
        // Touch k1 so k2 becomes LRU
        assert!(cache.get(&k1).is_some());
        cache.insert(k3.clone(), dummy_frame(2048, 2048));
        assert!(cache.get(&k1).is_some());
        assert!(cache.get(&k2).is_none());
        assert!(cache.get(&k3).is_some());
        assert_eq!(budget.snapshot().cpu_cache_bytes, 32 * 1024 * 1024);
    }
}
