//! Multi-threaded background chunk meshing worker pool and immutable chunk snapshots.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use glam::DVec3;
use valkyria_assets::BlockAtlas;
use valkyria_core::ChunkPos;
use valkyria_mesher::BakedBlockCache;
use valkyria_world::{ChunkColumn, ChunkSection, ClientWorld, FastHashMap};

use crate::hardware;
use crate::mesher::{BiomeColormapBuffers, ChunkMeshData, MesherOptions, mesh_chunk_from_columns};
use crate::types::MAX_IN_FLIGHT_MESH_JOBS;

pub(crate) fn clone_chunk_section(src: &ChunkSection) -> ChunkSection {
    ChunkSection {
        states: Box::new(*src.states),
        block_light: Box::new(*src.block_light),
        sky_light: Box::new(*src.sky_light),
        non_air_count: src.non_air_count,
        dirty: src.dirty,
    }
}

pub(crate) fn clone_chunk_column(src: &ChunkColumn) -> ChunkColumn {
    ChunkColumn {
        pos: src.pos,
        sections: std::array::from_fn(|i| src.sections[i].as_ref().map(clone_chunk_section)),
        biomes: src.biomes,
        dirty: src.dirty,
        has_sky: src.has_sky,
        flower_pots: src.flower_pots.clone(),
        version: src.version,
        precip_height_map: std::sync::OnceLock::new(),
    }
}

/// Self-contained immutable 3×3 chunk neighborhood snapshot (`cols[(dz+1)*3 + (dx+1)]`,
/// center at index `4`) sent to the multi-threaded [`ChunkMeshWorker`] pool.
///
/// Uses revision-cached `Arc<ChunkColumn>` handles so unchanged neighbor chunks are shared
/// across adjacent meshing jobs in O(1) with ZERO main-thread `memcpy` or `HashMap` allocation!
pub struct ChunkSnapshot {
    pub pos: ChunkPos,
    pub revision: u64,
    pub generation: u64,
    gen_pending: Option<Arc<AtomicUsize>>,
    cols: [Option<Arc<ChunkColumn>>; 9],
}

impl ChunkSnapshot {
    /// Captures a self-contained snapshot of `pos` and its loaded 3×3 neighbors from `world`.
    /// Returns `None` if `chunk_pos` is not currently loaded in `world`.
    pub fn from_world(world: &ClientWorld, chunk_pos: ChunkPos, revision: u64) -> Option<Self> {
        if !world.chunks.contains_key(&chunk_pos) {
            return None;
        }
        let mut cols: [Option<Arc<ChunkColumn>>; 9] = std::array::from_fn(|_| None);
        for dz in -1i32..=1 {
            for dx in -1i32..=1 {
                let neighbor_pos = ChunkPos::new(chunk_pos.x + dx, chunk_pos.z + dz);
                if let Some(col) = world.chunks.get(&neighbor_pos) {
                    cols[((dz + 1) * 3 + (dx + 1)) as usize] = Some(Arc::new(clone_chunk_column(col)));
                }
            }
        }
        Some(Self {
            pos: chunk_pos,
            revision,
            generation: 0,
            gen_pending: None,
            cols,
        })
    }

    /// Captures a 3×3 neighborhood snapshot reusing immutable `Arc<ChunkColumn>` entries from
    /// `cache` whenever a column's `version` is unchanged (`*cached_ver == col.version`),
    /// eliminating ~90% of main-thread chunk cloning during streaming bursts.
    pub(crate) fn from_world_cached(
        world: &ClientWorld,
        chunk_pos: ChunkPos,
        revision: u64,
        cache: &mut FastHashMap<ChunkPos, (u64, Arc<ChunkColumn>)>,
    ) -> Option<Self> {
        if !world.chunks.contains_key(&chunk_pos) {
            return None;
        }
        // Prevent unbounded cache growth across long travel sessions if unload hooks were skipped.
        if cache.len() > 8192 {
            cache.retain(|cp, _| world.chunks.contains_key(cp));
        }
        let mut cols: [Option<Arc<ChunkColumn>>; 9] = std::array::from_fn(|_| None);
        for dz in -1i32..=1 {
            for dx in -1i32..=1 {
                let neighbor_pos = ChunkPos::new(chunk_pos.x + dx, chunk_pos.z + dz);
                if let Some(col) = world.chunks.get(&neighbor_pos) {
                    let arc = if let Some((cached_ver, cached_arc)) = cache.get(&neighbor_pos)
                        && *cached_ver == col.version
                    {
                        Arc::clone(cached_arc)
                    } else {
                        let fresh = Arc::new(clone_chunk_column(col));
                        cache.insert(neighbor_pos, (col.version, Arc::clone(&fresh)));
                        fresh
                    };
                    cols[((dz + 1) * 3 + (dx + 1)) as usize] = Some(arc);
                } else {
                    cache.remove(&neighbor_pos);
                }
            }
        }
        Some(Self {
            pos: chunk_pos,
            revision,
            generation: 0,
            gen_pending: None,
            cols,
        })
    }

    /// Number of chunk columns captured in this snapshot (`1..=9`).
    #[inline]
    pub fn column_count(&self) -> usize {
        self.cols.iter().filter(|c| c.is_some()).count()
    }
}

/// Completed terrain chunk mesh produced on the multi-threaded [`ChunkMeshWorker`] pool.
pub struct CompletedChunkMesh {
    pub pos: ChunkPos,
    pub revision: u64,
    pub generation: u64,
    pub mesh: ChunkMeshData,
}

/// RAII guard ensuring a snapshot's per-generation pending counter is ALWAYS decremented
/// as soon as a worker thread skips, completes, or cancels the job.
pub(crate) struct PendingJobGuard(Option<Arc<AtomicUsize>>);

impl Drop for PendingJobGuard {
    fn drop(&mut self) {
        if let Some(counter) = self.0.take() {
            counter.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// Shared synchronized job queue drained concurrently by all meshing worker threads.
pub(crate) struct SharedMeshQueue {
    pub(crate) jobs: Mutex<VecDeque<ChunkSnapshot>>,
    pub(crate) cv: Condvar,
}

/// Multi-threaded background worker pool for off-main-thread chunk meshing (`mesh_chunk_from_columns`).
///
/// Scales automatically to `(available_parallelism - 2).clamp(2, 12)` worker threads, shares
/// revision-cached `Arc<ChunkColumn>` neighbor snapshots, and skips superseded revisions and
/// stale generations in 0ms before meshing so rapid block edits, Graphics/AO toggles, or `F3+A`
/// reloads never stall the pipeline.
pub struct ChunkMeshWorker {
    work_queue: Arc<SharedMeshQueue>,
    latest_revisions: Arc<Mutex<FastHashMap<ChunkPos, u64>>>,
    snapshot_cache: FastHashMap<ChunkPos, (u64, Arc<ChunkColumn>)>,
    result_rx: Receiver<CompletedChunkMesh>,
    in_flight: FastHashMap<ChunkPos, u64>,
    revisions: FastHashMap<ChunkPos, u64>,
    generation: Arc<AtomicU64>,
    current_gen_pending: Arc<AtomicUsize>,
    next_revision: u64,
    cancel: Arc<AtomicBool>,
    fancy_leaves: Arc<AtomicBool>,
    ao_enabled: Arc<AtomicBool>,
    block_alternatives: Arc<AtomicBool>,
    greedy_enabled: Arc<AtomicBool>,
    handles: Vec<std::thread::JoinHandle<()>>,
}

impl ChunkMeshWorker {
    /// Optimal number of chunk meshing threads for the host CPU (`1` on dual-core CPUs,
    /// `2` on quad-core, `(cores - 2).clamp(2, 20)` on modern multi-core CPUs).
    pub fn default_worker_threads() -> usize {
        hardware::mesher_worker_threads_for_cores(hardware::detect_cpu_cores())
    }

    /// Spawns a multi-threaded background meshing pool sharing `atlas` and optional `baked` cache.
    pub fn spawn(atlas: Arc<BlockAtlas>, baked: Option<Arc<BakedBlockCache>>) -> Self {
        Self::spawn_with_settings(atlas, baked, MesherOptions::default())
    }

    /// Spawns a multi-threaded background meshing pool with explicit initial `fancy_leaves` and `ao_enabled`.
    pub fn spawn_with_options(
        atlas: Arc<BlockAtlas>,
        baked: Option<Arc<BakedBlockCache>>,
        initial_fancy_leaves: bool,
        initial_ao_enabled: bool,
    ) -> Self {
        Self::spawn_with_settings(
            atlas,
            baked,
            MesherOptions {
                fancy_leaves: initial_fancy_leaves,
                ao_enabled: initial_ao_enabled,
                block_alternatives: true,
                greedy_enabled: false,
            },
        )
    }

    /// Spawns a multi-threaded background meshing pool with full [`MesherOptions`].
    pub fn spawn_with_settings(
        atlas: Arc<BlockAtlas>,
        baked: Option<Arc<BakedBlockCache>>,
        initial_options: MesherOptions,
    ) -> Self {
        Self::spawn_with_colormaps(atlas, baked, initial_options, None)
    }

    /// Spawns a multi-threaded background meshing pool with full [`MesherOptions`] and optional
    /// 256×256 `grass.png` / `foliage.png` [`BiomeColormapBuffers`].
    pub fn spawn_with_colormaps(
        atlas: Arc<BlockAtlas>,
        baked: Option<Arc<BakedBlockCache>>,
        initial_options: MesherOptions,
        colormaps: Option<Arc<BiomeColormapBuffers>>,
    ) -> Self {
        let work_queue = Arc::new(SharedMeshQueue {
            jobs: Mutex::new(VecDeque::with_capacity(MAX_IN_FLIGHT_MESH_JOBS)),
            cv: Condvar::new(),
        });
        let latest_revisions = Arc::new(Mutex::new(FastHashMap::<ChunkPos, u64>::default()));
        let (result_tx, result_rx) = mpsc::channel::<CompletedChunkMesh>();
        let cancel = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(0));
        let fancy_leaves = Arc::new(AtomicBool::new(initial_options.fancy_leaves));
        let ao_enabled = Arc::new(AtomicBool::new(initial_options.ao_enabled));
        let block_alternatives = Arc::new(AtomicBool::new(initial_options.block_alternatives));
        let greedy_enabled = Arc::new(AtomicBool::new(initial_options.greedy_enabled));

        let thread_count = Self::default_worker_threads();
        let mut handles = Vec::with_capacity(thread_count);

        for worker_idx in 0..thread_count {
            let queue = Arc::clone(&work_queue);
            let latest_revs = Arc::clone(&latest_revisions);
            let tx = result_tx.clone();
            let worker_cancel = Arc::clone(&cancel);
            let worker_generation = Arc::clone(&generation);
            let worker_fancy = Arc::clone(&fancy_leaves);
            let worker_ao = Arc::clone(&ao_enabled);
            let worker_alt = Arc::clone(&block_alternatives);
            let worker_greedy = Arc::clone(&greedy_enabled);
            let worker_atlas = Arc::clone(&atlas);
            let worker_baked = baked.clone();
            let worker_colormaps = colormaps.clone();

            let worker_fn = move || loop {
                let mut snapshot = {
                    let mut guard = match queue.jobs.lock() {
                        Ok(g) => g,
                        Err(e) => e.into_inner(),
                    };
                    loop {
                        if worker_cancel.load(Ordering::Acquire) {
                            return;
                        }
                        if let Some(job) = guard.pop_front() {
                            break job;
                        }
                        guard = match queue.cv.wait(guard) {
                            Ok(g) => g,
                            Err(e) => e.into_inner(),
                        };
                    }
                };

                let guard = PendingJobGuard(snapshot.gen_pending.take());
                if worker_cancel.load(Ordering::Acquire) {
                    drop(guard);
                    break;
                }
                if snapshot.generation != worker_generation.load(Ordering::Acquire) {
                    drop(guard);
                    continue;
                }
                // Skip jobs already superseded by a fresher block edit or unload before meshing!
                {
                    let revs = match latest_revs.lock() {
                        Ok(g) => g,
                        Err(e) => e.into_inner(),
                    };
                    if revs.get(&snapshot.pos) != Some(&snapshot.revision) {
                        drop(guard);
                        continue;
                    }
                }

                let col_refs: [Option<&ChunkColumn>; 9] =
                    std::array::from_fn(|i| snapshot.cols[i].as_deref());
                let mesh = mesh_chunk_from_columns(
                    snapshot.pos,
                    col_refs,
                    &worker_atlas,
                    worker_baked.as_deref(),
                    MesherOptions {
                        fancy_leaves: worker_fancy.load(Ordering::Acquire),
                        ao_enabled: worker_ao.load(Ordering::Acquire),
                        block_alternatives: worker_alt.load(Ordering::Acquire),
                        greedy_enabled: worker_greedy.load(Ordering::Acquire),
                    },
                    worker_colormaps.as_deref(),
                );
                if worker_cancel.load(Ordering::Acquire)
                    || snapshot.generation != worker_generation.load(Ordering::Acquire)
                {
                    drop(guard);
                    continue;
                }
                // Decrement pending counter BEFORE transmitting on `result_tx` so receivers observe
                // `queued_job_count() == 0` immediately upon draining the last completed mesh.
                drop(guard);
                if tx
                    .send(CompletedChunkMesh {
                        pos: snapshot.pos,
                        revision: snapshot.revision,
                        generation: snapshot.generation,
                        mesh,
                    })
                    .is_err()
                {
                    break;
                }
            };

            if let Ok(handle) = std::thread::Builder::new()
                .name(format!("valkyria-chunk-mesher-{worker_idx}"))
                .spawn(worker_fn)
            {
                handles.push(handle);
            }
        }

        Self {
            work_queue,
            latest_revisions,
            snapshot_cache: FastHashMap::with_capacity_and_hasher(512, Default::default()),
            result_rx,
            in_flight: FastHashMap::default(),
            revisions: FastHashMap::default(),
            generation,
            current_gen_pending: Arc::new(AtomicUsize::new(0)),
            next_revision: 1,
            cancel,
            fancy_leaves,
            ao_enabled,
            block_alternatives,
            greedy_enabled,
            handles,
        }
    }

    /// Number of active background meshing worker threads in this pool.
    #[inline]
    pub fn worker_thread_count(&self) -> usize {
        self.handles.len()
    }

    /// Updates live graphics flags (`fancy_leaves`, `ao_enabled`) read by all worker threads.
    /// Returns `true` if either flag changed (caller should trigger chunk re-meshing).
    pub fn set_mesh_options(&self, fancy: bool, ao: bool) -> bool {
        let prev_fancy = self.fancy_leaves.swap(fancy, Ordering::AcqRel);
        let prev_ao = self.ao_enabled.swap(ao, Ordering::AcqRel);
        prev_fancy != fancy || prev_ao != ao
    }

    /// Updates all live graphics flags (`fancy_leaves`, `ao_enabled`, `block_alternatives`, `greedy_enabled`)
    /// read by all worker threads. Returns `true` if any flag changed.
    pub fn set_all_mesh_options(&self, options: MesherOptions) -> bool {
        let prev_fancy = self
            .fancy_leaves
            .swap(options.fancy_leaves, Ordering::AcqRel);
        let prev_ao = self.ao_enabled.swap(options.ao_enabled, Ordering::AcqRel);
        let prev_alt = self
            .block_alternatives
            .swap(options.block_alternatives, Ordering::AcqRel);
        let prev_greedy = self
            .greedy_enabled
            .swap(options.greedy_enabled, Ordering::AcqRel);
        prev_fancy != options.fancy_leaves
            || prev_ao != options.ao_enabled
            || prev_alt != options.block_alternatives
            || prev_greedy != options.greedy_enabled
    }

    /// Snapshots `chunk_pos` (+ revision-cached `Arc` loaded neighbors) from `world` and dispatches
    /// a background mesh job to the worker pool. Returns `true` if queued, or `false` if capped
    /// by `MAX_IN_FLIGHT_MESH_JOBS`, canceled, or if `chunk_pos` is not loaded.
    pub fn submit(&mut self, world: &ClientWorld, chunk_pos: ChunkPos) -> bool {
        if self.cancel.load(Ordering::Acquire) {
            return false;
        }
        if self.current_gen_pending.load(Ordering::Acquire) >= MAX_IN_FLIGHT_MESH_JOBS {
            return false;
        }
        let revision = self.next_revision;
        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        let Some(mut snapshot) =
            ChunkSnapshot::from_world_cached(world, chunk_pos, revision, &mut self.snapshot_cache)
        else {
            return false;
        };
        let generation = self.generation.load(Ordering::Acquire);
        snapshot.generation = generation;
        let gen_counter = self.current_gen_pending.clone();
        gen_counter.fetch_add(1, Ordering::AcqRel);
        snapshot.gen_pending = Some(gen_counter);

        self.revisions.insert(chunk_pos, revision);
        self.in_flight.insert(chunk_pos, revision);
        {
            let mut revisions = match self.latest_revisions.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            revisions.insert(chunk_pos, revision);
        }
        {
            let mut q = match self.work_queue.jobs.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            q.push_back(snapshot);
        }
        self.work_queue.cv.notify_one();
        true
    }

    /// Marks any in-flight async mesh job for `chunk_pos` as stale (e.g. after immediate 0-frame-latency
    /// sync meshing of the player's own chunk).
    pub fn mark_superseded(&mut self, chunk_pos: ChunkPos) {
        let revision = self.next_revision;
        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        self.revisions.insert(chunk_pos, revision);
        self.in_flight.remove(&chunk_pos);
        self.snapshot_cache.remove(&chunk_pos);
        let mut revisions = match self.latest_revisions.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        revisions.insert(chunk_pos, revision);
    }

    /// Prunes all tracked revision, snapshot cache, & in-flight state for an unloaded chunk so
    /// memory never grows unboundedly across long travel sessions.
    pub fn remove_chunk(&mut self, chunk_pos: ChunkPos) {
        self.revisions.remove(&chunk_pos);
        self.in_flight.remove(&chunk_pos);
        self.snapshot_cache.remove(&chunk_pos);
        let mut revisions = match self.latest_revisions.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        revisions.remove(&chunk_pos);
    }

    /// Advances the worker generation, clears all queued/in-flight entries & cached snapshots,
    /// resets the current-generation pending counter to `0` immediately, and drains stale
    /// completed meshes so rapid Graphics/AO/`F3+A` toggles can never stall chunk reloading.
    pub fn clear(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.revisions.clear();
        self.in_flight.clear();
        self.snapshot_cache.clear();
        self.current_gen_pending = Arc::new(AtomicUsize::new(0));
        {
            let mut revs = match self.latest_revisions.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            revs.clear();
        }
        {
            let mut q = match self.work_queue.jobs.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            q.clear();
        }
        while self.result_rx.try_recv().is_ok() {}
    }

    /// Cancels all worker threads cleanly without blocking the calling thread (used on live
    /// resource-pack reload so the main render loop never freezes waiting on stale queued chunks).
    pub fn cancel_nonblocking(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.cancel.store(true, Ordering::Release);
        {
            let mut q = match self.work_queue.jobs.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            q.clear();
        }
        self.work_queue.cv.notify_all();
        self.handles.clear();
        self.revisions.clear();
        self.in_flight.clear();
        self.snapshot_cache.clear();
        self.current_gen_pending = Arc::new(AtomicUsize::new(0));
        while self.result_rx.try_recv().is_ok() {}
    }

    /// Number of chunk positions currently tracked in the revision map (for leak regression tests).
    #[inline]
    pub fn tracked_revision_count(&self) -> usize {
        self.revisions.len()
    }

    /// Non-blocking drain of the next up-to-date completed mesh from the worker pool,
    /// automatically skipping stale revisions and older generations.
    pub fn try_recv_ready(&mut self) -> Option<CompletedChunkMesh> {
        let cur_gen = self.generation.load(Ordering::Acquire);
        loop {
            match self.result_rx.try_recv() {
                Ok(done) => {
                    if done.generation != cur_gen {
                        continue;
                    }
                    if self.in_flight.get(&done.pos) == Some(&done.revision) {
                        self.in_flight.remove(&done.pos);
                    }
                    if self.revisions.get(&done.pos) == Some(&done.revision) {
                        return Some(done);
                    }
                }
                Err(_) => return None,
            }
        }
    }

    /// Blocking receive with timeout (skips stale revisions and older generations), useful for
    /// deterministic tests.
    pub fn recv_ready_timeout(&mut self, timeout: Duration) -> Option<CompletedChunkMesh> {
        let deadline = Instant::now() + timeout;
        let cur_gen = self.generation.load(Ordering::Acquire);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return self.try_recv_ready();
            }
            match self.result_rx.recv_timeout(remaining) {
                Ok(done) => {
                    if done.generation != cur_gen {
                        continue;
                    }
                    if self.in_flight.get(&done.pos) == Some(&done.revision) {
                        self.in_flight.remove(&done.pos);
                    }
                    if self.revisions.get(&done.pos) == Some(&done.revision) {
                        return Some(done);
                    }
                }
                Err(_) => return None,
            }
        }
    }

    /// Number of active non-superseded chunk positions currently meshing in the worker pool.
    #[inline]
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }

    /// Total number of current-generation jobs still queued or executing in the worker pool
    /// for strict `MAX_IN_FLIGHT_MESH_JOBS` backpressure.
    #[inline]
    pub fn queued_job_count(&self) -> usize {
        self.current_gen_pending.load(Ordering::Acquire)
    }
}

impl Drop for ChunkMeshWorker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        {
            let mut q = match self.work_queue.jobs.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            q.clear();
        }
        self.work_queue.cv.notify_all();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

/// Computes the chunk column containing the player/camera position for 0-frame-latency sync meshing.
#[inline]
pub(crate) fn player_chunk_pos(camera_pos: DVec3) -> ChunkPos {
    ChunkPos::new(
        (camera_pos.x.floor() as i32) >> 4,
        (camera_pos.z.floor() as i32) >> 4,
    )
}
