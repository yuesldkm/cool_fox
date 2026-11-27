//! Opt-in frame timing in release builds. CPU times sum scopes that
//! finished between host presents, so threads and nested scopes can overlap.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::Host;

#[derive(Clone, Copy)]
pub(crate) enum Stage {
    Recording,
    Barrier,
    SubmitLock,
    Prepare,
    Fence,
    Readback,
    TextureRefresh,
    TextureQueue,
    BakeUpload,
    Shader,
    Pipeline,
    PipelineWait,
    Pace,
    Present,
}

const STAGES: usize = Stage::Present as usize + 1;
static NS: [AtomicU64; STAGES] = [const { AtomicU64::new(0) }; STAGES];
static TEXTURE_READ_BYTES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_FRAME_PROFILE"))
}

pub(crate) struct Measure(Option<Instant>, Stage);

pub(crate) fn measure(stage: Stage) -> Measure {
    Measure(on().then(Instant::now), stage)
}

impl Drop for Measure {
    fn drop(&mut self) {
        if let Some(started) = self.0 {
            NS[self.1 as usize].fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
        }
    }
}

pub(crate) fn add(stage: Stage, elapsed: Duration) {
    if on() {
        NS[stage as usize].fetch_add(elapsed.as_nanos() as u64, Relaxed);
    }
}

pub(crate) fn texture_refresh(elapsed: Duration, bytes: usize) {
    if on() {
        NS[Stage::TextureRefresh as usize].fetch_add(elapsed.as_nanos() as u64, Relaxed);
        TEXTURE_READ_BYTES.fetch_add(bytes as u64, Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Frames {
    last: Option<Instant>,
    counts: [u64; 7],
    memory: Option<(Instant, Option<[[u64; 4]; 2]>)>,
}

impl Frames {
    pub(super) fn record(&mut self, host: &Host, frame: u64, width: u32, height: u32, format: i32) {
        let now = Instant::now();
        let frame_ms = self
            .last
            .replace(now)
            .map(|last| (now - last).as_secs_f64() * 1e3);
        if self
            .memory
            .as_ref()
            .is_none_or(|(last, _)| now - *last >= Duration::from_secs(1))
        {
            self.memory = Some((now, host.video_memory_groups()));
        }
        let memory = self.memory.and_then(|(_, sample)| sample);
        let gpu = host.span_sample();
        let ns = NS.each_ref().map(|s| s.swap(0, Relaxed));
        let ms = |stage: Stage| ns[stage as usize] as f64 / 1e6;
        let (shader_hits, shader_misses) = crate::shader_cache::counts();
        let (pso_created, pso_loaded) = crate::pipeline::host_counts();
        let counts = [
            crate::draw::drawn(),
            crate::draw::dispatched(),
            shader_hits,
            shader_misses,
            pso_created,
            pso_loaded,
            crate::draw::HEAP_TEXTURE_BYTES.load(Relaxed),
        ];
        let [
            draws,
            dispatches,
            shader_hits,
            shader_misses,
            pso_created,
            pso_loaded,
            texture_bytes,
        ] = std::array::from_fn(|i| counts[i].saturating_sub(self.counts[i]));
        self.counts = counts;
        let texture_read_bytes = TEXTURE_READ_BYTES.swap(0, Relaxed);
        tracing::info!(
            target: "victory_gpu::frame_profile",
            frame,
            width,
            height,
            dxgi_format = format,
            frame_ms = frame_ms.unwrap_or_default(),
            record_ms = ms(Stage::Recording),
            barrier_record_ms = ms(Stage::Barrier),
            submit_lock_ms = ms(Stage::SubmitLock),
            prepare_ms = ms(Stage::Prepare),
            fence_wait_ms = ms(Stage::Fence),
            copy_back_ms = ms(Stage::Readback),
            texture_refresh_ms = ms(Stage::TextureRefresh),
            texture_queue_ms = ms(Stage::TextureQueue),
            bake_upload_ms = ms(Stage::BakeUpload),
            pso_wait_ms = ms(Stage::PipelineWait),
            pso_worker_ms = ms(Stage::Pipeline),
            shader_worker_ms = ms(Stage::Shader),
            title_pace_ms = ms(Stage::Pace),
            dxgi_present_ms = ms(Stage::Present),
            direct_queue_ms = gpu.as_ref().map(|s| s.queue_ms),
            between_submissions_ms = gpu.as_ref().map(|s| s.between_ms),
            longest_submit_ms = gpu.as_ref().map(|s| s.longest_ms),
            gpu_samples = gpu.as_ref().map(|s| s.submissions),
            gpu_pending = gpu.as_ref().map(|s| s.pending),
            gpu_missed = gpu.as_ref().map(|s| s.missed),
            tile_tail_groups = super::TILE_TAIL_GROUPS.swap(0, Relaxed),
            draws,
            dispatches,
            shader_hits,
            shader_misses,
            pso_created,
            pso_loaded,
            pso_pending = crate::pipeline::making(),
            heap_texture_mib = texture_bytes as f64 / (1 << 20) as f64,
            texture_read_mib = texture_read_bytes as f64 / (1 << 20) as f64,
            vram_used_mib = memory.map(|[local, _]| local[1] >> 20),
            vram_budget_mib = memory.map(|[local, _]| local[0] >> 20),
            shared_vram_used_mib = memory.map(|[_, shared]| shared[1] >> 20),
            commit_headroom_mib = crate::residency::headroom().map(|n| n >> 20),
            "frame profile"
        );
    }
}
