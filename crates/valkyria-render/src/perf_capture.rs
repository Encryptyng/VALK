//! Per-frame CPU/GPU telemetry samples and low-overhead rolling `.local/perf_capture.log` capture.

use std::time::Instant;

use crate::GpuState;
use crate::types::RenderStats;

/// Lightweight per-frame CPU timing & scene-count sample emitted by `valkyria-muninn`
/// and aggregated every 0.5s into `.local/perf_capture.log` (zero per-frame allocations/IO).
#[derive(Clone, Copy, Debug, Default)]
pub struct LiveCpuPerfSample {
    pub pump_ns: u32,
    pub phys_ns: u32,
    pub ents_ns: u32,
    pub fp_part_ns: u32,
    pub sky_sh_ns: u32,
    pub tags_ns: u32,
    pub hud_ov_ns: u32,
    pub total_ents: u32,
    pub total_tes: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LiveGpuPerfSample {
    pub upload_ns: u64,
    pub cull_ns: u64,
    pub sync_ns: u64,
    pub wait_ns: u64,
    pub acquire_ns: u64,
    pub encode_submit_ns: u64,
    pub present_ns: u64,
    pub hud_rebuilt: bool,
    pub nametag_rebuilt: bool,
    pub lit_draws: u32,
    pub lit_tris: u32,
    pub gpu_boxes: u32,
    pub tag_anchors: u32,
    pub ui_draws: u32,
    pub solid_cmds: u32,
    pub cutout_cmds: u32,
    pub trans_draws: u32,
    pub fp_pass: bool,
}

pub(crate) struct LivePerfCapture {
    pub(crate) enabled: bool,
    pub(crate) start_time: Instant,
    pub(crate) file: Option<std::fs::File>,
    pub(crate) last_render_end: Option<Instant>,
    pub(crate) frames: u64,
    pub(crate) gap_ns: u64,
    pub(crate) ctrl_ns: u64,
    pub(crate) chunk_ns: u64,
    pub(crate) upload_ns: u64,
    pub(crate) cull_ns: u64,
    pub(crate) sync_ns: u64,
    pub(crate) wait_ns: u64,
    pub(crate) acquire_ns: u64,
    pub(crate) encode_submit_ns: u64,
    pub(crate) present_ns: u64,
    pub(crate) pump_ns: u64,
    pub(crate) phys_ns: u64,
    pub(crate) ents_ns: u64,
    pub(crate) fp_part_ns: u64,
    pub(crate) sky_sh_ns: u64,
    pub(crate) tags_ns: u64,
    pub(crate) hud_ov_ns: u64,
    pub(crate) hud_rebuilds: u32,
    pub(crate) tag_rebuilds: u32,
    pub(crate) last_cpu: LiveCpuPerfSample,
    pub(crate) last_gpu: LiveGpuPerfSample,
}

impl LivePerfCapture {
    pub(crate) fn disabled() -> Self {
        Self {
            enabled: false,
            start_time: Instant::now(),
            file: None,
            last_render_end: None,
            frames: 0,
            gap_ns: 0,
            ctrl_ns: 0,
            chunk_ns: 0,
            upload_ns: 0,
            cull_ns: 0,
            sync_ns: 0,
            wait_ns: 0,
            acquire_ns: 0,
            encode_submit_ns: 0,
            present_ns: 0,
            pump_ns: 0,
            phys_ns: 0,
            ents_ns: 0,
            fp_part_ns: 0,
            sky_sh_ns: 0,
            tags_ns: 0,
            hud_ov_ns: 0,
            hud_rebuilds: 0,
            tag_rebuilds: 0,
            last_cpu: LiveCpuPerfSample::default(),
            last_gpu: LiveGpuPerfSample::default(),
        }
    }

    pub(crate) fn new() -> Self {
        let enabled = std::env::var("VALKYRIA_PERF_CAPTURE")
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let file = if enabled {
            let dir = &valkyria_core::game_paths::paths().valk;
            let _ = std::fs::create_dir_all(dir);
            std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(dir.join("perf_capture.log"))
                .ok()
        } else {
            None
        };
        Self {
            enabled,
            start_time: Instant::now(),
            file,
            last_render_end: None,
            frames: 0,
            gap_ns: 0,
            ctrl_ns: 0,
            chunk_ns: 0,
            upload_ns: 0,
            cull_ns: 0,
            sync_ns: 0,
            wait_ns: 0,
            acquire_ns: 0,
            encode_submit_ns: 0,
            present_ns: 0,
            pump_ns: 0,
            phys_ns: 0,
            ents_ns: 0,
            fp_part_ns: 0,
            sky_sh_ns: 0,
            tags_ns: 0,
            hud_ov_ns: 0,
            hud_rebuilds: 0,
            tag_rebuilds: 0,
            last_cpu: LiveCpuPerfSample::default(),
            last_gpu: LiveGpuPerfSample::default(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record(
        &mut self,
        gap_ns: u64,
        ctrl_ns: u64,
        chunk_ns: u64,
        cpu: Option<LiveCpuPerfSample>,
        gpu: LiveGpuPerfSample,
    ) {
        if !self.enabled {
            return;
        }
        self.frames += 1;
        self.gap_ns += gap_ns;
        self.ctrl_ns += ctrl_ns;
        self.chunk_ns += chunk_ns;
        self.upload_ns += gpu.upload_ns;
        self.cull_ns += gpu.cull_ns;
        self.sync_ns += gpu.sync_ns;
        self.wait_ns += gpu.wait_ns;
        self.acquire_ns += gpu.acquire_ns;
        self.encode_submit_ns += gpu.encode_submit_ns;
        self.present_ns += gpu.present_ns;
        if gpu.hud_rebuilt {
            self.hud_rebuilds += 1;
        }
        if gpu.nametag_rebuilt {
            self.tag_rebuilds += 1;
        }
        self.last_gpu = gpu;
        if let Some(c) = cpu {
            self.pump_ns += u64::from(c.pump_ns);
            self.phys_ns += u64::from(c.phys_ns);
            self.ents_ns += u64::from(c.ents_ns);
            self.fp_part_ns += u64::from(c.fp_part_ns);
            self.sky_sh_ns += u64::from(c.sky_sh_ns);
            self.tags_ns += u64::from(c.tags_ns);
            self.hud_ov_ns += u64::from(c.hud_ov_ns);
            self.last_cpu = c;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn flush_window(
        &mut self,
        elapsed_secs: f32,
        fps: f32,
        gpu: &GpuState,
        stats: &RenderStats,
        screen_open: bool,
        perf_context: &str,
    ) {
        if !self.enabled || self.frames == 0 {
            return;
        }
        use std::io::Write;
        let d = self.frames as f64 * 1000.0; // ns -> avg us
        let t = self.start_time.elapsed().as_secs_f32();
        let inv_s = 1.0 / elapsed_secs.max(0.001);
        let g = self.last_gpu;
        let c = self.last_cpu;
        let mode_label: String = if let Some(ref vk) = gpu.vk_fast {
            vk.present_mode_label().to_string()
        } else {
            format!("{:?}", gpu.config.present_mode)
        };
        let line = format!(
            "[t={:.1}s] FPS={:.0} ({:.3}ms) res={}x{} mode={} scr={} chunks={}/{} tris={} | FRAME_US: gap={:.1} ctrl={:.1} chunk={:.1} upl={:.1} cull={:.1} sync={:.1} wait={:.1} acq={:.1} enc_sub={:.1} pres={:.1} | CTRL_US: pump={:.1} phys={:.1} ents={:.1} fp_part={:.1} sky_sh={:.1} tags={:.1} hud_ov={:.1} | COUNTS: ents={} tes={} gpu_boxes={} lit_draws={} lit_tris={} tags={}(reb={:.0}/s) hud_reb={:.0}/s ui_draws={} solid_mdi={} cutout_mdi={} trans={} fp={} | {}\n",
            t,
            fps,
            1000.0 / fps.max(1.0),
            gpu.config.width,
            gpu.config.height,
            mode_label,
            u8::from(screen_open),
            stats.visible_chunks,
            stats.total_chunks,
            stats.visible_tris,
            self.gap_ns as f64 / d,
            self.ctrl_ns as f64 / d,
            self.chunk_ns as f64 / d,
            self.upload_ns as f64 / d,
            self.cull_ns as f64 / d,
            self.sync_ns as f64 / d,
            self.wait_ns as f64 / d,
            self.acquire_ns as f64 / d,
            self.encode_submit_ns as f64 / d,
            self.present_ns as f64 / d,
            self.pump_ns as f64 / d,
            self.phys_ns as f64 / d,
            self.ents_ns as f64 / d,
            self.fp_part_ns as f64 / d,
            self.sky_sh_ns as f64 / d,
            self.tags_ns as f64 / d,
            self.hud_ov_ns as f64 / d,
            c.total_ents,
            c.total_tes,
            g.gpu_boxes,
            g.lit_draws,
            g.lit_tris,
            g.tag_anchors,
            self.tag_rebuilds as f32 * inv_s,
            self.hud_rebuilds as f32 * inv_s,
            g.ui_draws,
            g.solid_cmds,
            g.cutout_cmds,
            g.trans_draws,
            u8::from(g.fp_pass),
            perf_context,
        );
        if let Some(ref mut f) = self.file {
            let _ = f.write_all(line.as_bytes());
            let _ = f.flush();
        }
        self.frames = 0;
        self.gap_ns = 0;
        self.ctrl_ns = 0;
        self.chunk_ns = 0;
        self.upload_ns = 0;
        self.cull_ns = 0;
        self.sync_ns = 0;
        self.wait_ns = 0;
        self.acquire_ns = 0;
        self.encode_submit_ns = 0;
        self.present_ns = 0;
        self.pump_ns = 0;
        self.phys_ns = 0;
        self.ents_ns = 0;
        self.fp_part_ns = 0;
        self.sky_sh_ns = 0;
        self.tags_ns = 0;
        self.hud_ov_ns = 0;
        self.hud_rebuilds = 0;
        self.tag_rebuilds = 0;
    }
}
