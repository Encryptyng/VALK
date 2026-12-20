//! Host hardware capability detection and automatic performance/memory tiering.
//!
//! Probes CPU logical core count, total physical system RAM, GPU device type, and Vulkan
//! `DEVICE_LOCAL` VRAM budget so older / low-VRAM / dual-core PCs automatically use smaller
//! terrain slabs, smaller per-frame staging arenas, conservative mesher thread counts, and
//! `MemoryUsage` hints — while modern 8+ GB VRAM systems keep full high-throughput budgets.

use ash::vk;
use wgpu_hal::api::Vulkan as HalVulkan;

// Vulkan enumeration order can change when a display or an external GPU is attached.
// Both the launcher's probe and the renderer derive the key from the same API.
pub(crate) fn adapter_id(adapter: &wgpu::Adapter) -> String {
    let info = adapter.get_info();
    let prefix = format!("{:04x}:{:04x}", info.vendor, info.device);
    // SAFETY: the instance owns this physical device and both are borrowed only
    // inside as_hal. get_physical_device_properties2 is core as of Vulkan 1.1.
    let uuid = unsafe {
        adapter.as_hal::<HalVulkan, _, _>(|hal| {
            let hal = hal?;
            let shared = hal.shared_instance();
            if shared.instance_api_version() < vk::API_VERSION_1_1 {
                return None;
            }
            let instance = shared.raw_instance();
            let device = hal.raw_physical_device();
            if instance.get_physical_device_properties(device).api_version < vk::API_VERSION_1_1 {
                return None;
            }
            let mut ids = vk::PhysicalDeviceIDProperties::default();
            let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut ids);
            instance.get_physical_device_properties2(device, &mut props);
            Some(u128::from_be_bytes(ids.device_uuid)).filter(|id| *id != 0)
        })
    };
    match uuid {
        Some(id) => format!("{prefix}:{id:032x}"),
        None => format!("{prefix}:{}", info.name),
    }
}

/// Query without opening a game window, reading profiles or creating a logical device.
pub fn vulkan_adapters() -> Vec<valkyria_core::gpu::Adapter> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..Default::default()
    });
    instance.enumerate_adapters(wgpu::Backends::VULKAN)
        .into_iter()
        .filter_map(|adapter| {
            let info = adapter.get_info();
            if info.device_type == wgpu::DeviceType::Cpu {
                return None;
            }
            Some(valkyria_core::gpu::Adapter {
                id: adapter_id(&adapter),
                name: info.name,
                integrated: info.device_type == wgpu::DeviceType::IntegratedGpu,
            })
        })
        .collect()
}


/// Coarse hardware capability tier used to size VRAM arenas, slabs, and default budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HardwareTier {
    /// <= 1 GiB VRAM, <= 4 GiB RAM, <= 2 CPU threads, software adapter, or `VALKYRIA_LOW_MEM=1`.
    UltraLow,
    /// <= 2.5 GiB VRAM, <= 8 GiB RAM, or integrated GPU with <= 4 GiB effective VRAM.
    Low,
    /// <= 6 GiB VRAM or <= 6 CPU threads.
    Medium,
    /// Modern high-memory GPU (> 6 GiB VRAM), > 8 GiB system RAM, and > 6 CPU threads.
    High,
}

impl HardwareTier {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::UltraLow => "Ultra-Low (Potato / Low-Mem)",
            Self::Low => "Low (Legacy / iGPU / 2GB VRAM)",
            Self::Medium => "Medium (Mid-Range)",
            Self::High => "High (Enthusiast)",
        }
    }
}

/// Detected host CPU, RAM, and GPU memory profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HardwareProfile {
    pub cpu_cores: usize,
    pub system_ram_mib: u64,
    pub vram_mib: u64,
    pub device_type: wgpu::DeviceType,
    pub low_memory_override: bool,
    pub tier: HardwareTier,
}

impl HardwareProfile {
    /// Pure deterministic hardware tier classification (unit-tested across legacy & modern specs).
    pub fn classify(
        cpu_cores: usize,
        system_ram_mib: u64,
        vram_mib: u64,
        device_type: wgpu::DeviceType,
        low_memory_override: bool,
    ) -> Self {
        let cores = cpu_cores.max(1);
        let tier = if low_memory_override
            || device_type == wgpu::DeviceType::Cpu
            || vram_mib <= 1024
            || system_ram_mib <= 4096
            || cores <= 2
        {
            HardwareTier::UltraLow
        } else if vram_mib <= 2560
            || system_ram_mib <= 8192
            || (device_type == wgpu::DeviceType::IntegratedGpu && vram_mib <= 4096)
        {
            HardwareTier::Low
        } else if vram_mib <= 6144 || cores <= 6 {
            HardwareTier::Medium
        } else {
            HardwareTier::High
        };
        Self {
            cpu_cores: cores,
            system_ram_mib,
            vram_mib,
            device_type,
            low_memory_override,
            tier,
        }
    }

    /// Keep smaller automatic or forced UltraLow budgets and the measured adapter data.
    fn with_gpu_budget(mut self, weak_gpu: bool) -> Self {
        if weak_gpu {
            self.tier = self.tier.min(HardwareTier::Low);
        }
        self
    }

    /// Probes CPU cores, system RAM, and GPU adapter VRAM to build the live [`HardwareProfile`].
    pub fn detect_for_adapter(adapter: &wgpu::Adapter) -> Self {
        let cpu_cores = detect_cpu_cores();
        let system_ram_mib = detect_system_ram_mib();
        let info = adapter.get_info();
        let vram_mib = probe_adapter_vram_mib(adapter, info.device_type, system_ram_mib);
        let low_mem = low_memory_mode_env();
        Self::classify(cpu_cores, system_ram_mib, vram_mib, info.device_type, low_mem)
            .with_gpu_budget(weak_gpu_mode_env())
    }

    /// Returns `(first_slab_verts, first_slab_indices, big_slab_verts, big_slab_indices)` for
    /// `TerrainGpuArena`. High tier preserves the exact 40 MiB RTX 5080 slab sizing; Low/UltraLow
    /// tiers use 4× smaller slabs (~10 MiB) to prevent VRAM OOM on 1–2 GB legacy GPUs.
    #[inline]
    pub const fn terrain_slab_capacities(self) -> (u32, u32, u32, u32) {
        match self.tier {
            HardwareTier::High => (262_144, 524_288, 2_097_152, 4_194_304),
            HardwareTier::Medium => (262_144, 524_288, 1_048_576, 2_097_152),
            HardwareTier::Low => (131_072, 262_144, 524_288, 1_048_576),
            HardwareTier::UltraLow => (131_072, 262_144, 262_144, 524_288),
        }
    }

    /// Initial per-slot persistently-mapped linear ring arena bytes for `VkFastRenderer`.
    /// High tier keeps `16 MiB` (`3 × 16 = 48 MiB`); Low/UltraLow starts at `4 MiB` (`12 MiB`
    /// total, dynamically growing only if a frame needs more) to save 36 MiB on tight systems.
    #[inline]
    pub const fn vk_initial_arena_bytes(self) -> u64 {
        match self.tier {
            HardwareTier::High => 16 * 1024 * 1024,
            HardwareTier::Medium => 8 * 1024 * 1024,
            HardwareTier::Low | HardwareTier::UltraLow => 4 * 1024 * 1024,
        }
    }

    /// Optimal `wgpu::MemoryHints` for this hardware tier.
    #[inline]
    pub const fn wgpu_memory_hints(self) -> wgpu::MemoryHints {
        match self.tier {
            HardwareTier::High | HardwareTier::Medium => wgpu::MemoryHints::Performance,
            HardwareTier::Low | HardwareTier::UltraLow => wgpu::MemoryHints::MemoryUsage,
        }
    }
}

/// Returns `true` when the user or launcher enabled Low-Memory Compatibility Mode (`VALKYRIA_LOW_MEM=1`).
#[inline]
pub fn low_memory_mode_env() -> bool {
    std::env::var("VALKYRIA_LOW_MEM")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// The launcher selects this for the lifetime of the client. Cache it outside the frame loop.
#[inline]
pub fn weak_gpu_mode_env() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("VALK_WEAK_GPU").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
    })
}

/// Keep trilinear mipmaps but limit extra texture fetches on surfaces seen at a grazing angle.
pub(crate) fn terrain_anisotropy_limit() -> u16 {
    if weak_gpu_mode_env() { 2 } else { 8 }
}

/// Logical CPU core count (`>= 1`).
#[inline]
pub fn detect_cpu_cores() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
}

/// Computes optimal background chunk-mesher worker count for `cores`:
/// - Dual-core (`<= 2`): `1` worker so meshing never starves the main/render thread
/// - Quad-core (`3..=4`): `2` workers
/// - Modern 6+ cores: `(cores - 2).clamp(2, 20)`
#[inline]
pub const fn mesher_worker_threads_for_cores(cores: usize) -> usize {
    if cores <= 2 {
        1
    } else if cores <= 4 {
        2
    } else {
        let w = cores.saturating_sub(2);
        if w > 20 { 20 } else { w }
    }
}

/// Recommends first-run default `(render_distance, fancy_graphics)` BEFORE GPU init when no
/// `options.txt` exists yet (never overrides an existing user `options.txt`).
pub fn recommended_first_run_video_defaults() -> (u8, bool) {
    let cores = detect_cpu_cores();
    let ram = detect_system_ram_mib();
    if low_memory_mode_env() || cores <= 2 || ram <= 4096 {
        (6, false)
    } else if cores <= 4 || ram <= 8192 {
        (8, false)
    } else {
        (12, true)
    }
}

/// Total physical system RAM in MiB (`8192` fallback if OS query is unavailable).
pub fn detect_system_ram_mib() -> u64 {
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_extended_virtual: u64,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        }
        let mut ms = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if unsafe { GlobalMemoryStatusEx(&mut ms) } != 0 && ms.ull_total_phys > 0 {
            return ms.ull_total_phys / (1024 * 1024);
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/meminfo") {
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    if let Some(kb) = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                        return kb / 1024;
                    }
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut bytes = 0u64;
        let mut size = std::mem::size_of::<u64>();
        // SAFETY: hw.memsize returns a uint64_t. A null newp performs a read.
        let status = unsafe {
            libc::sysctlbyname(c"hw.memsize".as_ptr(), std::ptr::addr_of_mut!(bytes).cast(),
                &mut size, std::ptr::null_mut(), 0)
        };
        if status == 0 && bytes > 0 {
            return bytes / (1024 * 1024);
        }
    }
    8192
}

/// Estimates adapter dedicated VRAM in MiB (exact `DEVICE_LOCAL` heap sum on Vulkan;
/// safe heuristic on DX12/Metal/GL).
fn probe_adapter_vram_mib(
    adapter: &wgpu::Adapter,
    device_type: wgpu::DeviceType,
    system_ram_mib: u64,
) -> u64 {
    let vk_vram = unsafe {
        adapter.as_hal::<HalVulkan, _, _>(|opt| {
            let hal_adapter = opt?;
            let inst = hal_adapter.shared_instance().raw_instance();
            let phd = hal_adapter.raw_physical_device();
            let mem_props = inst.get_physical_device_memory_properties(phd);
            let mut best_heap: u64 = 0;
            let mut sum_device_local: u64 = 0;
            for i in 0..mem_props.memory_heap_count as usize {
                let heap = mem_props.memory_heaps[i];
                if heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL) {
                    sum_device_local = sum_device_local.saturating_add(heap.size);
                    best_heap = best_heap.max(heap.size);
                }
            }
            let bytes = if device_type == wgpu::DeviceType::IntegratedGpu {
                // On UMA iGPUs, `DEVICE_LOCAL` often reports half or all of system RAM; cap
                // conservatively at half system RAM so an 8 GB iGPU laptop stays in Low tier.
                best_heap.min((system_ram_mib / 2) * 1024 * 1024)
            } else {
                // Discrete GPUs may expose both VRAM and a 256 MiB BAR aperture; take largest heap.
                best_heap.max(sum_device_local.min(best_heap.saturating_add(512 * 1024 * 1024)))
            };
            Some(bytes / (1024 * 1024))
        })
    };
    if let Some(mib) = vk_vram
        && mib > 0
    {
        return mib;
    }

    match device_type {
        wgpu::DeviceType::Cpu => 512,
        wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::VirtualGpu => {
            (system_ram_mib / 4).clamp(512, 4096)
        }
        wgpu::DeviceType::DiscreteGpu => {
            // Non-Vulkan discrete GPU (DX12/Metal/GL): infer safely from max_buffer_size + RAM.
            let max_buf_mib = adapter.limits().max_buffer_size / (1024 * 1024);
            if max_buf_mib >= 1024 && system_ram_mib >= 12288 {
                8192
            } else if max_buf_mib >= 512 {
                4096
            } else {
                2048
            }
        }
        wgpu::DeviceType::Other => 2048,
    }
}

/// Displays a native Windows error popup (plus stderr log) when GPU startup cannot proceed.
/// No-op dialog during automated tests so headless CI never blocks.
pub fn show_startup_error_dialog(title: &str, message: &str) {
    eprintln!("[Valk] {title}: {message}");
    #[cfg(all(target_os = "windows", not(test)))]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(
                hwnd: isize,
                lp_text: *const u16,
                lp_caption: *const u16,
                u_type: u32,
            ) -> i32;
        }
        let mut text_w: Vec<u16> = message.encode_utf16().collect();
        text_w.push(0);
        let mut title_w: Vec<u16> = title.encode_utf16().collect();
        title_w.push(0);
        // MB_OK (0x0) | MB_ICONERROR (0x10)
        unsafe {
            let _ = MessageBoxW(0, text_w.as_ptr(), title_w.as_ptr(), 0x10);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_tier_classifies_legacy_mid_and_flagship_pcs_accurately() {
        // 1. Old dual-core laptop with Intel HD 4000 & 4 GB RAM -> UltraLow
        let potato = HardwareProfile::classify(2, 4096, 512, wgpu::DeviceType::IntegratedGpu, false);
        assert_eq!(potato.tier, HardwareTier::UltraLow);
        assert_eq!(potato.vk_initial_arena_bytes(), 4 * 1024 * 1024);
        assert!(matches!(potato.wgpu_memory_hints(), wgpu::MemoryHints::MemoryUsage));
        assert_eq!(potato.terrain_slab_capacities(), (131_072, 262_144, 262_144, 524_288));

        // 2. GTX 750 Ti / GTX 1050 2 GB + 8 GB RAM + 4-core i5 -> Low
        let legacy_2gb = HardwareProfile::classify(4, 8192, 2048, wgpu::DeviceType::DiscreteGpu, false);
        assert_eq!(legacy_2gb.tier, HardwareTier::Low);
        assert_eq!(legacy_2gb.vk_initial_arena_bytes(), 4 * 1024 * 1024);
        assert_eq!(legacy_2gb.terrain_slab_capacities(), (131_072, 262_144, 524_288, 1_048_576));

        // 3. Ryzen 5 5600 + RTX 3060 12 GB + 16 GB RAM -> High (12 logical threads!)
        let mid_modern = HardwareProfile::classify(12, 16384, 12288, wgpu::DeviceType::DiscreteGpu, false);
        assert_eq!(mid_modern.tier, HardwareTier::High);

        // 4. GTX 1660 6 GB + 16 GB RAM + 6-core -> Medium
        let mid_6gb = HardwareProfile::classify(6, 16384, 6144, wgpu::DeviceType::DiscreteGpu, false);
        assert_eq!(mid_6gb.tier, HardwareTier::Medium);
        assert_eq!(mid_6gb.vk_initial_arena_bytes(), 8 * 1024 * 1024);

        // 5. Ryzen 9 9950X3D (32T) + RTX 5080 (16 GB) + 32 GB RAM -> High (unchanged!)
        let flagship = HardwareProfile::classify(32, 32768, 16384, wgpu::DeviceType::DiscreteGpu, false);
        assert_eq!(flagship.tier, HardwareTier::High);
        assert_eq!(flagship.vk_initial_arena_bytes(), 16 * 1024 * 1024);
        assert!(matches!(flagship.wgpu_memory_hints(), wgpu::MemoryHints::Performance));
        assert_eq!(flagship.terrain_slab_capacities(), (262_144, 524_288, 2_097_152, 4_194_304));

        // 6. Low-memory override forces UltraLow even on flagship hardware!
        let forced = HardwareProfile::classify(32, 32768, 16384, wgpu::DeviceType::DiscreteGpu, true);
        assert_eq!(forced.tier, HardwareTier::UltraLow);

        // 7. Software WARP / llvmpipe always UltraLow
        let warp = HardwareProfile::classify(16, 16384, 4096, wgpu::DeviceType::Cpu, false);
        assert_eq!(warp.tier, HardwareTier::UltraLow);
    }

    #[test]
    fn weak_gpu_only_caps_the_detected_tier() {
        let high = HardwareProfile::classify(16, 32768, 8192, wgpu::DeviceType::DiscreteGpu, false);
        assert_eq!(high.with_gpu_budget(false), high);
        let capped = high.with_gpu_budget(true);
        assert_eq!(capped, HardwareProfile { tier: HardwareTier::Low, ..high });
        assert_eq!(capped.vk_initial_arena_bytes(), 4 * 1024 * 1024);
        assert!(matches!(capped.wgpu_memory_hints(), wgpu::MemoryHints::MemoryUsage));

        let forced = HardwareProfile::classify(16, 32768, 8192, wgpu::DeviceType::DiscreteGpu, true);
        let tiny = HardwareProfile::classify(4, 4096, 1024, wgpu::DeviceType::IntegratedGpu, false);
        for profile in [forced, tiny] {
            assert_eq!(profile.with_gpu_budget(true), profile);
            assert_eq!(profile.tier, HardwareTier::UltraLow);
        }
    }

    #[test]
    fn mesher_worker_count_scales_safely_from_dual_core_to_32_threads() {
        assert_eq!(mesher_worker_threads_for_cores(1), 1);
        assert_eq!(mesher_worker_threads_for_cores(2), 1);
        assert_eq!(mesher_worker_threads_for_cores(3), 2);
        assert_eq!(mesher_worker_threads_for_cores(4), 2);
        assert_eq!(mesher_worker_threads_for_cores(6), 4);
        assert_eq!(mesher_worker_threads_for_cores(12), 10);
        assert_eq!(mesher_worker_threads_for_cores(32), 20);
    }

    #[test]
    fn detect_system_ram_returns_positive_mib() {
        assert!(detect_system_ram_mib() >= 256);
    }
}

// Filled once by the live window, after the renderer has selected its actual path.
// Headless previews and GPU enumeration must not override F3.
pub(crate) static WINDOW_GPU: std::sync::OnceLock<(String, &'static str)> = std::sync::OnceLock::new();

pub fn window_gpu() -> Option<(&'static str, &'static str)> {
    WINDOW_GPU.get().map(|(adapter, backend)| (adapter.as_str(), *backend))
}

pub fn renderer_label(backend: &str) -> &'static str {
    match backend {
        "Vulkan-Fast" => "Vulkan Fast",
        "Vulkan" => "Vulkan (wgpu)",
        "Dx12" => "DirectX 12 (wgpu)",
        "Gl" => "OpenGL (wgpu)",
        "Metal" => "Metal (wgpu)",
        _ => "wgpu",
    }
}
