//! Asynchronous resource job system and deduplicated GPU/asset cache (`FR-030`).
//!
//! Matches Celestia's `ResourceSystem` and `AsyncResourceCache` (`test/unit/resourcesystem_test.cpp`).
//! Uses a real FIFO worker thread pool on native targets and inline execution on `wasm32`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::hash::Hash;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Condvar;
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::thread::{self, JoinHandle};

#[cfg(not(target_arch = "wasm32"))]
type BoxedTask = Box<dyn FnOnce() + Send + 'static>;

/// Type-erased cache maintenance hook registered with [`ResourceSystem`].
pub trait ResourceCacheHandle: Send + Sync {
    /// Drain completed decoded items into uploaded resources up to `budget_bytes`.
    fn drain_ready(&self, budget_bytes: usize) -> usize;
    /// Evict unpinned entries not accessed for more than `grace_frames` frames.
    fn purge_stale(&self, grace_frames: u64);
}

#[cfg(not(target_arch = "wasm32"))]
struct WorkerQueue {
    tasks: Mutex<(VecDeque<BoxedTask>, bool)>,
    cv: Condvar,
}

#[cfg(not(target_arch = "wasm32"))]
impl WorkerQueue {
    fn new() -> Self {
        Self {
            tasks: Mutex::new((VecDeque::new(), false)),
            cv: Condvar::new(),
        }
    }

    fn push(&self, task: BoxedTask) {
        if let Ok(mut guard) = self.tasks.lock() {
            guard.0.push_back(task);
            self.cv.notify_one();
        }
    }

    fn pop_blocking(&self) -> Option<BoxedTask> {
        let Ok(mut guard) = self.tasks.lock() else {
            return None;
        };
        loop {
            if let Some(task) = guard.0.pop_front() {
                return Some(task);
            }
            if guard.1 {
                return None;
            }
            let Ok(next) = self.cv.wait(guard) else {
                return None;
            };
            guard = next;
        }
    }

    fn shutdown(&self) {
        if let Ok(mut guard) = self.tasks.lock() {
            guard.1 = true;
            self.cv.notify_all();
        }
    }
}

struct SystemInner {
    worker_count: usize,
    #[cfg(not(target_arch = "wasm32"))]
    queue: Arc<WorkerQueue>,
    #[cfg(not(target_arch = "wasm32"))]
    workers: Mutex<Vec<JoinHandle<()>>>,
    frame_count: Mutex<u64>,
    upload_budget_bytes: Mutex<usize>,
    purge_interval_frames: Mutex<u64>,
    grace_frames: Mutex<u64>,
    caches: Mutex<Vec<std::sync::Weak<dyn ResourceCacheHandle>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for SystemInner {
    fn drop(&mut self) {
        self.queue.shutdown();
        if let Ok(mut workers) = self.workers.lock() {
            for handle in workers.drain(..) {
                let _ = handle.join();
            }
        }
    }
}

/// Shared asynchronous task scheduler and frame-budgeted cache coordinator (`FR-030`).
#[derive(Clone)]
pub struct ResourceSystem {
    inner: Arc<SystemInner>,
}

impl Default for ResourceSystem {
    fn default() -> Self {
        Self::new_auto()
    }
}

impl ResourceSystem {
    /// Default per-frame upload budget (`4 MiB`).
    pub const DEFAULT_UPLOAD_BUDGET_BYTES: usize = 4 * 1024 * 1024;
    /// Default purge interval in frames (`60`).
    pub const DEFAULT_PURGE_INTERVAL_FRAMES: u64 = 60;
    /// Default stale grace window in frames (`300`).
    pub const DEFAULT_GRACE_FRAMES: u64 = 300;

    /// Create a [`ResourceSystem`] auto-detecting available CPU parallelism (`>= 1` worker).
    #[must_use]
    pub fn new_auto() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let count = thread::available_parallelism()
            .map_or(1, std::num::NonZeroUsize::get)
            .max(1);
        #[cfg(target_arch = "wasm32")]
        let count = 1;
        Self::with_workers(count)
    }

    /// Create a [`ResourceSystem`] with an explicit `worker_count` (`>= 1`).
    #[must_use]
    pub fn with_workers(worker_count: usize) -> Self {
        let count = worker_count.max(1);
        #[cfg(not(target_arch = "wasm32"))]
        let queue = Arc::new(WorkerQueue::new());
        #[cfg(not(target_arch = "wasm32"))]
        let mut workers = Vec::with_capacity(count);
        #[cfg(not(target_arch = "wasm32"))]
        for _ in 0..count {
            let q = Arc::clone(&queue);
            if let Ok(handle) = thread::Builder::new()
                .name(String::from("alestia-res"))
                .spawn(move || {
                    while let Some(task) = q.pop_blocking() {
                        task();
                    }
                })
            {
                workers.push(handle);
            }
        }

        Self {
            inner: Arc::new(SystemInner {
                worker_count: count,
                #[cfg(not(target_arch = "wasm32"))]
                queue,
                #[cfg(not(target_arch = "wasm32"))]
                workers: Mutex::new(workers),
                frame_count: Mutex::new(0),
                upload_budget_bytes: Mutex::new(Self::DEFAULT_UPLOAD_BUDGET_BYTES),
                purge_interval_frames: Mutex::new(Self::DEFAULT_PURGE_INTERVAL_FRAMES),
                grace_frames: Mutex::new(Self::DEFAULT_GRACE_FRAMES),
                caches: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Configured number of worker threads.
    #[must_use]
    pub fn worker_count(&self) -> usize {
        self.inner.worker_count
    }

    /// Submit a background task (executed in strict FIFO order when `worker_count() == 1`).
    #[cfg_attr(
        target_arch = "wasm32",
        expect(
            clippy::unused_self,
            reason = "wasm32 executes tasks inline instead of queuing onto worker threads"
        )
    )]
    pub fn submit<F>(&self, task: F)
    where
        F: FnOnce() + Send + 'static,
    {
        #[cfg(not(target_arch = "wasm32"))]
        self.inner.queue.push(Box::new(task));
        #[cfg(target_arch = "wasm32")]
        task();
    }

    /// Increment the logical frame counter and return the new frame number.
    #[must_use]
    pub fn begin_frame(&self) -> u64 {
        if let Ok(mut guard) = self.inner.frame_count.lock() {
            *guard = guard.saturating_add(1);
            *guard
        } else {
            0
        }
    }

    /// Current logical frame counter.
    #[must_use]
    pub fn frame_count(&self) -> u64 {
        self.inner.frame_count.lock().map_or(0, |g| *g)
    }

    /// Per-frame GPU upload byte budget.
    #[must_use]
    pub fn upload_budget_bytes(&self) -> usize {
        self.inner
            .upload_budget_bytes
            .lock()
            .map_or(Self::DEFAULT_UPLOAD_BUDGET_BYTES, |g| *g)
    }

    /// Configure the per-frame GPU upload byte budget.
    pub fn set_upload_budget_bytes(&self, bytes: usize) {
        if let Ok(mut g) = self.inner.upload_budget_bytes.lock() {
            *g = bytes;
        }
    }

    /// Configure how often [`Self::purge_if_due`] evicts stale resources (in frames).
    pub fn set_purge_interval_frames(&self, interval: u64) {
        if let Ok(mut g) = self.inner.purge_interval_frames.lock() {
            *g = interval.max(1);
        }
    }

    /// Configure the grace window (in frames) before unpinned unused resources are purged.
    pub fn set_grace_frames(&self, grace: u64) {
        if let Ok(mut g) = self.inner.grace_frames.lock() {
            *g = grace;
        }
    }

    fn register_cache(&self, handle: std::sync::Weak<dyn ResourceCacheHandle>) {
        if let Ok(mut caches) = self.inner.caches.lock() {
            caches.push(handle);
        }
    }

    /// Drain pending decoded assets across all registered caches within the upload byte budget.
    #[must_use]
    pub fn drain_caches(&self) -> usize {
        let budget = self.upload_budget_bytes();
        let mut total = 0_usize;
        let active = self.live_caches();
        for cache in active {
            let remaining = budget.saturating_sub(total);
            total = total.saturating_add(cache.drain_ready(remaining));
            if total >= budget {
                break;
            }
        }
        total
    }

    /// Purge stale unpinned entries across all registered caches when `frame_count` hits the purge interval.
    pub fn purge_if_due(&self) {
        let frame = self.frame_count();
        let interval = self
            .inner
            .purge_interval_frames
            .lock()
            .map_or(Self::DEFAULT_PURGE_INTERVAL_FRAMES, |g| *g);
        if frame == 0 || !frame.is_multiple_of(interval) {
            return;
        }
        let grace = self
            .inner
            .grace_frames
            .lock()
            .map_or(Self::DEFAULT_GRACE_FRAMES, |g| *g);
        for cache in self.live_caches() {
            cache.purge_stale(grace);
        }
    }

    fn live_caches(&self) -> Vec<Arc<dyn ResourceCacheHandle>> {
        let Ok(mut caches) = self.inner.caches.lock() else {
            return Vec::new();
        };
        let mut live = Vec::new();
        caches.retain(|weak| {
            if let Some(arc) = weak.upgrade() {
                live.push(arc);
                true
            } else {
                false
            }
        });
        live
    }
}

/// Trait contract defining how an [`AsyncResourceCache`] resolves, decodes, and uploads assets.
pub trait ResourceTraits: Send + Sync + 'static {
    /// Lookup handle key (e.g. texture or mesh handle).
    type Handle: Copy + Eq + Ord + Hash + Send + Sync + 'static;
    /// Lightweight descriptor read synchronously before scheduling background decode.
    type Info: Send + 'static;
    /// CPU-side decoded payload produced on a worker thread.
    type CpuData: Send + 'static;
    /// Resident GPU/engine resource created on the main thread during `drain_ready`.
    type GpuResource: Send + Sync + 'static;

    /// Resolve `handle` to a descriptor, returning `None` if unknown.
    fn get_info(&self, handle: Self::Handle) -> Option<Self::Info>;
    /// Decode `info` on a worker thread, returning `None` on failure.
    fn decode(&self, info: Self::Info) -> Option<Self::CpuData>;
    /// Upload/finalize `data` on the frame thread during `drain_ready`.
    fn upload(&self, data: Self::CpuData) -> Self::GpuResource;
    /// Estimated resident GPU memory footprint in bytes.
    fn gpu_bytes(&self, resource: &Self::GpuResource) -> usize;
}

enum EntryState<R> {
    Loading,
    Ready {
        resource: Arc<R>,
        last_used_frame: u64,
    },
    Failed {
        failed_frame: u64,
    },
}

struct ReadyItem<H, C> {
    handle: H,
    data: Option<C>,
}

struct CacheInner<T: ResourceTraits> {
    system: ResourceSystem,
    traits: T,
    entries: Mutex<BTreeMap<T::Handle, EntryState<T::GpuResource>>>,
    pinned: Mutex<BTreeSet<T::Handle>>,
    ready_queue: Mutex<VecDeque<ReadyItem<T::Handle, T::CpuData>>>,
}

impl<T: ResourceTraits> ResourceCacheHandle for CacheInner<T> {
    fn drain_ready(&self, budget_bytes: usize) -> usize {
        let mut uploaded_bytes = 0_usize;
        let frame = self.system.frame_count();
        loop {
            let item = self.ready_queue.lock().ok().and_then(|mut q| q.pop_front());
            let Some(item) = item else {
                break;
            };
            match item.data {
                Some(cpu_data) => {
                    let gpu = self.traits.upload(cpu_data);
                    let bytes = self.traits.gpu_bytes(&gpu);
                    let arc = Arc::new(gpu);
                    if let Ok(mut entries) = self.entries.lock() {
                        entries.insert(
                            item.handle,
                            EntryState::Ready {
                                resource: arc,
                                last_used_frame: frame,
                            },
                        );
                    }
                    uploaded_bytes = uploaded_bytes.saturating_add(bytes);
                    if uploaded_bytes >= budget_bytes {
                        break;
                    }
                }
                None => {
                    if let Ok(mut entries) = self.entries.lock() {
                        entries.insert(
                            item.handle,
                            EntryState::Failed {
                                failed_frame: frame,
                            },
                        );
                    }
                }
            }
        }
        uploaded_bytes
    }

    fn purge_stale(&self, grace_frames: u64) {
        let now = self.system.frame_count();
        let pinned_snapshot = self
            .pinned
            .lock()
            .map_or_else(|_| BTreeSet::new(), |p| p.clone());
        if let Ok(mut entries) = self.entries.lock() {
            entries.retain(|handle, state| {
                if pinned_snapshot.contains(handle) {
                    return true;
                }
                match state {
                    EntryState::Loading => true,
                    EntryState::Ready {
                        last_used_frame, ..
                    } => now.saturating_sub(*last_used_frame) <= grace_frames,
                    EntryState::Failed { failed_frame } => {
                        now.saturating_sub(*failed_frame) <= grace_frames
                    }
                }
            });
        }
    }
}

/// Deduplicated asynchronous resource cache backed by [`ResourceSystem`] (`FR-030`).
pub struct AsyncResourceCache<T: ResourceTraits> {
    inner: Arc<CacheInner<T>>,
}

impl<T: ResourceTraits> AsyncResourceCache<T> {
    /// Create a cache registered with `system`.
    #[must_use]
    pub fn new(system: ResourceSystem, traits: T) -> Self {
        let inner = Arc::new(CacheInner {
            system,
            traits,
            entries: Mutex::new(BTreeMap::new()),
            pinned: Mutex::new(BTreeSet::new()),
            ready_queue: Mutex::new(VecDeque::new()),
        });
        let cloned = Arc::clone(&inner);
        let dyn_arc: Arc<dyn ResourceCacheHandle> = cloned;
        inner.system.register_cache(Arc::downgrade(&dyn_arc));
        Self { inner }
    }

    /// Look up `handle`: returns `Some(Arc<GpuResource>)` if resident, or schedules a
    /// deduplicated background decode and returns `None`.
    pub fn find(&self, handle: T::Handle) -> Option<Arc<T::GpuResource>> {
        let frame = self.inner.system.frame_count();
        let mut should_schedule = false;

        if let Ok(mut entries) = self.inner.entries.lock() {
            match entries.get_mut(&handle) {
                Some(EntryState::Ready {
                    resource,
                    last_used_frame,
                }) => {
                    *last_used_frame = frame;
                    return Some(Arc::clone(resource));
                }
                Some(EntryState::Loading | EntryState::Failed { .. }) => return None,
                None => {
                    if let Some(info) = self.inner.traits.get_info(handle) {
                        entries.insert(handle, EntryState::Loading);
                        should_schedule = true;
                        drop(entries);
                        let inner_clone = Arc::clone(&self.inner);
                        self.inner.system.submit(move || {
                            let decoded = inner_clone.traits.decode(info);
                            if let Ok(mut q) = inner_clone.ready_queue.lock() {
                                q.push_back(ReadyItem {
                                    handle,
                                    data: decoded,
                                });
                            }
                        });
                    } else {
                        entries.insert(
                            handle,
                            EntryState::Failed {
                                failed_frame: frame,
                            },
                        );
                    }
                }
            }
        }

        let _ = should_schedule;
        None
    }

    /// Number of entries currently tracked in the cache.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.entries.lock().map_or(0, |e| e.len())
    }

    /// Return `true` if no entries are tracked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Number of background-decoded items waiting for [`Self::drain_ready`].
    #[must_use]
    pub fn pending_ready(&self) -> usize {
        self.inner.ready_queue.lock().map_or(0, |q| q.len())
    }

    /// Pin `handle` so [`Self::purge_stale`] will not evict it.
    pub fn pin(&self, handle: T::Handle) {
        if let Ok(mut p) = self.inner.pinned.lock() {
            p.insert(handle);
        }
    }

    /// Unpin `handle`, allowing stale eviction again.
    pub fn unpin(&self, handle: T::Handle) {
        if let Ok(mut p) = self.inner.pinned.lock() {
            p.remove(&handle);
        }
    }

    /// Drain decoded entries up to `budget_bytes`, returning bytes uploaded.
    #[must_use]
    pub fn drain_ready(&self, budget_bytes: usize) -> usize {
        self.inner.drain_ready(budget_bytes)
    }

    /// Evict unpinned entries not used within the last `grace_frames` frames.
    pub fn purge_stale(&self, grace_frames: u64) {
        self.inner.purge_stale(grace_frames);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::*;

    struct TestResource {
        value: i32,
        bytes: usize,
        destroy_counter: Arc<AtomicUsize>,
    }

    impl Drop for TestResource {
        fn drop(&mut self) {
            self.destroy_counter.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct TestState {
        infos: BTreeMap<u32, (i32, bool)>,
        decode_count: AtomicUsize,
        upload_count: AtomicUsize,
        destroy_count: Arc<AtomicUsize>,
        bytes_per_resource: usize,
    }

    struct TestTraits {
        state: Arc<TestState>,
    }

    impl ResourceTraits for TestTraits {
        type Handle = u32;
        type Info = (i32, bool);
        type CpuData = i32;
        type GpuResource = TestResource;

        fn get_info(&self, handle: u32) -> Option<(i32, bool)> {
            self.state.infos.get(&handle).copied()
        }

        fn decode(&self, info: (i32, bool)) -> Option<i32> {
            self.state.decode_count.fetch_add(1, Ordering::SeqCst);
            if info.1 { None } else { Some(info.0) }
        }

        fn upload(&self, data: i32) -> TestResource {
            self.state.upload_count.fetch_add(1, Ordering::SeqCst);
            TestResource {
                value: data,
                bytes: self.state.bytes_per_resource,
                destroy_counter: Arc::clone(&self.state.destroy_count),
            }
        }

        fn gpu_bytes(&self, r: &TestResource) -> usize {
            r.bytes
        }
    }

    fn wait_for(mut pred: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !pred() {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(1));
        }
        true
    }

    #[test]
    fn worker_pool_executes_fifo_and_honors_worker_count() {
        let sys3 = ResourceSystem::with_workers(3);
        assert_eq!(sys3.worker_count(), 3);
        assert!(ResourceSystem::new_auto().worker_count() >= 1);

        let sys1 = ResourceSystem::with_workers(1);
        let order = Arc::new(Mutex::new(Vec::new()));
        for i in 0..5_u32 {
            let ord = Arc::clone(&order);
            sys1.submit(move || {
                if let Ok(mut g) = ord.lock() {
                    g.push(i);
                }
            });
        }
        assert!(wait_for(|| order.lock().is_ok_and(|g| g.len() == 5)));
        assert_eq!(
            order.lock().map(|g| g.clone()).unwrap_or_default(),
            vec![0, 1, 2, 3, 4]
        );
    }

    #[test]
    fn cache_deduplicates_respects_budget_pins_and_purges_stale() -> Result<(), String> {
        let sys = ResourceSystem::with_workers(1);
        let mut infos = BTreeMap::new();
        infos.insert(1, (10, false));
        infos.insert(2, (20, false));
        infos.insert(3, (30, false));
        infos.insert(4, (40, false));
        infos.insert(9, (99, true)); // decode fails

        let state = Arc::new(TestState {
            infos,
            decode_count: AtomicUsize::new(0),
            upload_count: AtomicUsize::new(0),
            destroy_count: Arc::new(AtomicUsize::new(0)),
            bytes_per_resource: 100,
        });

        let cache = AsyncResourceCache::new(
            sys.clone(),
            TestTraits {
                state: Arc::clone(&state),
            },
        );

        let _ = sys.begin_frame();
        // Repeated finds deduplicate to a single decode
        assert!(cache.find(1).is_none());
        assert!(cache.find(1).is_none());
        assert!(cache.find(2).is_none());
        assert!(cache.find(3).is_none());
        assert!(cache.find(4).is_none());
        assert!(cache.find(9).is_none());
        assert!(cache.find(999).is_none()); // missing info -> immediate Failed

        assert!(wait_for(|| cache.pending_ready() == 5));
        assert_eq!(state.decode_count.load(Ordering::SeqCst), 5);

        // Budget of 250 uploads at most 3 items of 100 bytes each
        let uploaded = cache.drain_ready(250);
        assert!((250..=300).contains(&uploaded));
        assert_eq!(state.upload_count.load(Ordering::SeqCst), 3);

        // Drain remaining items via ResourceSystem::drain_caches
        let _ = sys.drain_caches();
        assert_eq!(cache.pending_ready(), 0);
        assert_eq!(state.upload_count.load(Ordering::SeqCst), 4);
        assert_eq!(cache.find(1).ok_or("missing handle 1")?.value, 10);

        // Pin handle 2, advance frames past grace, purge stale
        cache.pin(2);
        sys.set_purge_interval_frames(4);
        sys.set_grace_frames(2);
        for _ in 0..7 {
            let _ = sys.begin_frame();
            let _ = cache.find(1);
            sys.purge_if_due();
        }
        // Handle 1 (touched) and 2 (pinned) remain; 3, 4, 9, 999 evicted
        assert_eq!(cache.len(), 2);
        assert_eq!(state.destroy_count.load(Ordering::SeqCst), 2);

        cache.unpin(2);
        cache.purge_stale(2);
        assert_eq!(cache.len(), 1);
        assert_eq!(state.destroy_count.load(Ordering::SeqCst), 3);
        Ok(())
    }
}
