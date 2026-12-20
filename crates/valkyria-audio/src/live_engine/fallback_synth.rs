//! Built-in procedural fallback synthesizer used when external .minecraft/assets/objects
//! OGG Vorbis assets are absent.

use std::f32::consts::TAU;

use crate::mixer::PcmClip;

use super::block_sounds::BlockSoundGroup;
// ============================================================================
// Procedural Fallback Synthesizer
// ============================================================================

/// Procedural synth patch category used when external `.ogg` assets are absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FallbackPatch {
    UiClick,
    BlockBreak(BlockSoundGroup),
    BlockPlace(BlockSoundGroup),
    BlockStep(BlockSoundGroup),
    Hurt,
    Splash,
    Explosion,
    Pop,
    Orb,
    LevelUp,
    Bow,
    Rain,
    CaveAmbient,
    Fizz,
    MobVoice,
    GenericTick,
}

impl FallbackPatch {
    /// Stable cache key prefix so synthesized clips share the LRU cache cleanly without
    /// colliding with real `"minecraft/sounds/..."` asset keys.
    pub fn cache_key(self) -> String {
        format!("__fallback__/{self:?}")
    }
}

/// Maps a Minecraft 1.8.9 sound event name (with or without `"minecraft:"` prefix)
/// to an appropriate procedural [`FallbackPatch`].
pub fn classify_fallback_patch(event_name: &str) -> FallbackPatch {
    let name = event_name.strip_prefix("minecraft:").unwrap_or(event_name);
    match name {
        "gui.button.press" | "random.click" | "random.wood_click" => FallbackPatch::UiClick,
        "dig.stone" => FallbackPatch::BlockBreak(BlockSoundGroup::Stone),
        "dig.wood" | "random.door_open" | "random.door_close" | "random.chestopen"
        | "random.chestclosed" => FallbackPatch::BlockBreak(BlockSoundGroup::Wood),
        "dig.grass" => FallbackPatch::BlockBreak(BlockSoundGroup::Grass),
        "dig.gravel" | "random.eat" => FallbackPatch::BlockBreak(BlockSoundGroup::Gravel),
        "dig.sand" => FallbackPatch::BlockBreak(BlockSoundGroup::Sand),
        "dig.glass" => FallbackPatch::BlockBreak(BlockSoundGroup::Glass),
        "dig.snow" => FallbackPatch::BlockBreak(BlockSoundGroup::Snow),
        "dig.cloth" => FallbackPatch::BlockBreak(BlockSoundGroup::Cloth),
        "step.stone" => FallbackPatch::BlockStep(BlockSoundGroup::Stone),
        "step.wood" => FallbackPatch::BlockStep(BlockSoundGroup::Wood),
        "step.grass" => FallbackPatch::BlockStep(BlockSoundGroup::Grass),
        "step.gravel" => FallbackPatch::BlockStep(BlockSoundGroup::Gravel),
        "step.sand" => FallbackPatch::BlockStep(BlockSoundGroup::Sand),
        "step.snow" => FallbackPatch::BlockStep(BlockSoundGroup::Snow),
        "step.cloth" => FallbackPatch::BlockStep(BlockSoundGroup::Cloth),
        "step.ladder" => FallbackPatch::BlockStep(BlockSoundGroup::Ladder),
        "mob.slime.big" => FallbackPatch::BlockBreak(BlockSoundGroup::Slime),
        "mob.slime.small" => FallbackPatch::BlockStep(BlockSoundGroup::Slime),
        "random.anvil_land" | "random.anvil_use" | "random.anvil_break" => {
            FallbackPatch::BlockPlace(BlockSoundGroup::Anvil)
        }
        "game.player.hurt"
        | "game.player.hurt.fall.small"
        | "game.player.hurt.fall.big"
        | "game.player.die"
        | "game.neutral.hurt"
        | "game.neutral.die"
        | "game.hostile.hurt"
        | "game.hostile.die"
        | "damage.hit" => FallbackPatch::Hurt,
        "game.player.swim.splash"
        | "game.player.swim"
        | "liquid.splash"
        | "liquid.water"
        | "liquid.lava"
        | "random.drink" => FallbackPatch::Splash,
        "ambient.weather.rain" => FallbackPatch::Rain,
        "ambient.weather.thunder" | "random.explode" => FallbackPatch::Explosion,
        "ambient.cave.cave" | "portal.portal" | "portal.travel" | "portal.trigger" => {
            FallbackPatch::CaveAmbient
        }
        "fire.fire" | "fire.ignite" | "random.fizz" => FallbackPatch::Fizz,
        "random.pop" | "liquid.lavapop" => FallbackPatch::Pop,
        "random.orb" => FallbackPatch::Orb,
        "random.levelup" => FallbackPatch::LevelUp,
        "random.bow" => FallbackPatch::Bow,
        "game.potion.smash" | "random.glass" => FallbackPatch::BlockBreak(BlockSoundGroup::Glass),
        "random.burp" => FallbackPatch::MobVoice,
        _ => {
            if name.starts_with("dig.") {
                FallbackPatch::BlockBreak(BlockSoundGroup::Stone)
            } else if name.starts_with("step.") {
                FallbackPatch::BlockStep(BlockSoundGroup::Stone)
            } else if name.contains("hurt")
                || name.contains("hit")
                || name.ends_with(".die")
                || name.ends_with(".death")
            {
                FallbackPatch::Hurt
            } else if name.contains("splash") || name.contains("swim") || name.starts_with("liquid.") {
                FallbackPatch::Splash
            } else if name.contains("rain") {
                FallbackPatch::Rain
            } else if name.contains("thunder") || name.contains("explode") {
                FallbackPatch::Explosion
            } else if name.contains("cave") || name.contains("portal") {
                FallbackPatch::CaveAmbient
            } else if name.contains("fire") || name.contains("fizz") {
                FallbackPatch::Fizz
            } else if name.starts_with("mob.") {
                if name.ends_with(".step") {
                    FallbackPatch::BlockStep(BlockSoundGroup::Stone)
                } else {
                    FallbackPatch::MobVoice
                }
            } else if name.contains("click") || name.contains("button") {
                FallbackPatch::UiClick
            } else {
                FallbackPatch::GenericTick
            }
        }
    }
}

/// Lightweight deterministic PRNG for noise generation inside procedural DSP patches.
struct SynthNoise {
    state: u64,
}

impl SynthNoise {
    const fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { 0xCAFE_BABE_1234_5678 } else { seed },
        }
    }

    #[inline]
    fn next_f32(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        // Map top 24 bits to [-1.0, 1.0].
        let unit = ((x >> 40) as u32) as f32 / ((1u32 << 24) as f32);
        unit * 2.0 - 1.0
    }
}

/// Synthesizes a crisp, bounded, mono `f32` procedural [`PcmClip`] for `patch`.
pub fn synthesize_fallback_clip(patch: FallbackPatch, sample_rate: u32) -> PcmClip {
    let sr = sample_rate.max(8_000);
    let sr_f = sr as f32;

    let samples = match patch {
        FallbackPatch::UiClick => {
            // Crisp tactile 35ms UI click: brief pitch-dropped sine + sharp transient snap.
            let len = (sr_f * 0.035) as usize;
            let mut noise = SynthNoise::new(0x1001);
            let mut out = Vec::with_capacity(len);
            let mut phase = 0.0f32;
            let mut prev_n = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = (-t * 140.0).exp() * smooth_attack(t, 0.0008);
                let freq = 1450.0 + 750.0 * (-t * 220.0).exp();
                phase += TAU * freq / sr_f;
                let tone = phase.sin() * 0.65 + (phase * 2.0).sin() * 0.25;
                let n = noise.next_f32();
                let hp = (n - prev_n) * 0.5;
                prev_n = n;
                let snap = hp * (-t * 320.0).exp() * 0.45;
                out.push(((tone * env) + snap) * 0.45);
            }
            out
        }
        FallbackPatch::BlockBreak(group) => synthesize_block_sound(group, true, sr),
        FallbackPatch::BlockPlace(BlockSoundGroup::Anvil) => {
            // Heavy ringing metallic anvil land (~260ms).
            let len = (sr_f * 0.26) as usize;
            let mut noise = SynthNoise::new(0xA471);
            let mut out = Vec::with_capacity(len);
            for i in 0..len {
                let t = i as f32 / sr_f;
                let att = smooth_attack(t, 0.0012);
                let ring = (TAU * 230.0 * t).sin() * (-t * 11.0).exp() * 0.35
                    + (TAU * 612.0 * t).sin() * (-t * 15.0).exp() * 0.32
                    + (TAU * 1185.0 * t).sin() * (-t * 22.0).exp() * 0.22
                    + (TAU * 1940.0 * t).sin() * (-t * 30.0).exp() * 0.14;
                let impact = noise.next_f32() * (-t * 160.0).exp() * 0.30;
                out.push((ring + impact) * att * 0.62);
            }
            out
        }
        FallbackPatch::BlockPlace(group) => synthesize_block_sound(group, true, sr),
        FallbackPatch::BlockStep(group) => synthesize_block_sound(group, false, sr),
        FallbackPatch::Hurt => {
            // Punchy damage hit: fast pitch-dropped low thud + slap noise (~135ms).
            let len = (sr_f * 0.135) as usize;
            let mut noise = SynthNoise::new(0xDEAD_BEEF);
            let mut out = Vec::with_capacity(len);
            let mut phase = 0.0f32;
            let mut lp = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let att = smooth_attack(t, 0.0015);
                let freq = 62.0 + 135.0 * (-t * 36.0).exp();
                phase += TAU * freq / sr_f;
                let body = phase.sin() * (-t * 22.0).exp() * 0.72;
                let raw_n = noise.next_f32();
                lp += 0.28 * (raw_n - lp);
                let slap = lp * (-t * 48.0).exp() * 0.52;
                out.push((body + slap) * att * 0.65);
            }
            out
        }
        FallbackPatch::Splash => {
            // Water splash burst (~180ms): filtered noise with bubbly modulation.
            let len = (sr_f * 0.18) as usize;
            let mut noise = SynthNoise::new(0x77A7);
            let mut out = Vec::with_capacity(len);
            let mut lp = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.006) * (-t * 16.0).exp();
                let raw = noise.next_f32();
                lp += 0.22 * (raw - lp);
                let bubble = (TAU * (360.0 + 220.0 * t * 4.0) * t).sin() * 0.16;
                out.push((lp * 0.65 + bubble) * env * 0.62);
            }
            out
        }
        FallbackPatch::Explosion => {
            // Deep boom (~280ms): sub-bass rumble + low-passed noise tail.
            let len = (sr_f * 0.28) as usize;
            let mut noise = SynthNoise::new(0xB00B);
            let mut out = Vec::with_capacity(len);
            let mut lp = 0.0f32;
            let mut phase = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.002) * (-t * 10.5).exp();
                let freq = 42.0 + 88.0 * (-t * 18.0).exp();
                phase += TAU * freq / sr_f;
                let raw = noise.next_f32();
                lp += 0.12 * (raw - lp);
                out.push((phase.sin() * 0.55 + lp * 0.9) * env * 0.75);
            }
            out
        }
        FallbackPatch::Pop => {
            // Item pickup pop (~45ms): fast upward pitch chirp.
            let len = (sr_f * 0.045) as usize;
            let mut out = Vec::with_capacity(len);
            let mut phase = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.002) * (-t * 75.0).exp();
                let freq = 380.0 + 780.0 * (1.0 - (-t * 60.0).exp());
                phase += TAU * freq / sr_f;
                out.push(phase.sin() * env * 0.52);
            }
            out
        }
        FallbackPatch::Orb => {
            // XP orb chime (~120ms): crystalline bell ping.
            let len = (sr_f * 0.12) as usize;
            let mut out = Vec::with_capacity(len);
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.002) * (-t * 24.0).exp();
                let chime = (TAU * 880.0 * t).sin() * 0.6 + (TAU * 1318.5 * t).sin() * 0.35;
                out.push(chime * env * 0.45);
            }
            out
        }
        FallbackPatch::LevelUp => {
            // Bright ascending 3-note arpeggio (~240ms) with continuous phase and click-free note transitions.
            let len = (sr_f * 0.24) as usize;
            let mut out = Vec::with_capacity(len);
            let mut phase = 0.0f32;
            let note_dur = 0.075f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let (freq, local_t, seg_len) = if t < note_dur {
                    (523.25f32, t, note_dur)
                } else if t < note_dur * 2.0 {
                    (659.25f32, t - note_dur, note_dur)
                } else {
                    (783.99f32, t - note_dur * 2.0, 0.24 - note_dur * 2.0)
                };
                phase += TAU * freq / sr_f;
                let rel = ((seg_len - local_t) / 0.006).clamp(0.0, 1.0);
                let env = smooth_attack(local_t, 0.002) * rel * (-t * 7.5).exp();
                let sig = phase.sin() * 0.65 + (phase * 2.0).sin() * 0.22;
                out.push(sig * env * 0.48);
            }
            out
        }
        FallbackPatch::Bow => {
            // Twangy bow release (~110ms).
            let len = (sr_f * 0.11) as usize;
            let mut noise = SynthNoise::new(0xB077);
            let mut out = Vec::with_capacity(len);
            let mut phase = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.0015) * (-t * 28.0).exp();
                let freq = 260.0 + 180.0 * (-t * 40.0).exp();
                phase += TAU * freq / sr_f;
                let twang = phase.sin() * 0.5 + (phase * 3.0).sin() * 0.18;
                let air = noise.next_f32() * (-t * 65.0).exp() * 0.25;
                out.push((twang + air) * env * 0.55);
            }
            out
        }
        FallbackPatch::Rain => {
            // Soft band-limited rain patter (~220ms).
            let len = (sr_f * 0.22) as usize;
            let mut noise = SynthNoise::new(0x5241_494E);
            let mut out = Vec::with_capacity(len);
            let mut lp_lo = 0.0f32;
            let mut lp_hi = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.015) * (-t * 7.5).exp();
                let raw = noise.next_f32();
                lp_lo += 0.06 * (raw - lp_lo);
                lp_hi += 0.32 * (raw - lp_hi);
                let band = lp_hi - lp_lo;
                out.push(band * env * 0.42);
            }
            out
        }
        FallbackPatch::CaveAmbient => {
            // Eerie dark resonant drone (~340ms) for cave/portal fallback.
            let len = (sr_f * 0.34) as usize;
            let mut noise = SynthNoise::new(0xCA7E_A3B1);
            let mut out = Vec::with_capacity(len);
            let mut lp = 0.0f32;
            let mut phase = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.035) * (-t * 4.8).exp();
                let freq = 110.0 + 18.0 * (TAU * 3.2 * t).sin();
                phase += TAU * freq / sr_f;
                let raw = noise.next_f32();
                lp += 0.08 * (raw - lp);
                let drone = phase.sin() * 0.45 + (phase * 1.498).sin() * 0.28 + lp * 0.35;
                out.push(drone * env * 0.48);
            }
            out
        }
        FallbackPatch::Fizz => {
            // Crisp high-passed sizzle/crackle (~150ms) for fire and steam fizz.
            let len = (sr_f * 0.15) as usize;
            let mut noise = SynthNoise::new(0xF122_C4AC);
            let mut out = Vec::with_capacity(len);
            let mut prev_n = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.004) * (-t * 17.0).exp();
                let raw = noise.next_f32();
                let hp = (raw - prev_n) * 0.5;
                prev_n = raw;
                let crackle = 0.6 + 0.4 * (TAU * 37.0 * t).sin().abs();
                out.push(hp * crackle * env * 0.58);
            }
            out
        }
        FallbackPatch::MobVoice => {
            // Organic low-mid resonant vocal call (~150ms) for mob idle/ambient fallback.
            let len = (sr_f * 0.15) as usize;
            let mut noise = SynthNoise::new(0x30B7_01CE);
            let mut out = Vec::with_capacity(len);
            let mut lp = 0.0f32;
            let mut phase = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.012) * (-t * 14.0).exp();
                let freq = 165.0 + 55.0 * (-t * 18.0).exp();
                phase += TAU * freq / sr_f;
                let raw = noise.next_f32();
                lp += 0.16 * (raw - lp);
                let voice = phase.sin() * 0.50 + (phase * 2.0).sin() * 0.26 + lp * 0.22;
                out.push(voice * env * 0.52);
            }
            out
        }
        FallbackPatch::GenericTick => {
            // Subtle clean 50ms fallback percussive tick.
            let len = (sr_f * 0.05) as usize;
            let mut out = Vec::with_capacity(len);
            for i in 0..len {
                let t = i as f32 / sr_f;
                let env = smooth_attack(t, 0.001) * (-t * 85.0).exp();
                out.push((TAU * 620.0 * t).sin() * env * 0.35);
            }
            out
        }
    };

    let mut samples = samples;
    apply_end_fade(&mut samples, ((sr / 250) as usize).max(8));
    for s in &mut samples {
        *s = s.clamp(-1.0, 1.0);
    }
    PcmClip::mono(samples, sr)
}

fn synthesize_block_sound(group: BlockSoundGroup, is_break: bool, sr: u32) -> Vec<f32> {
    let sr_f = sr as f32;
    let dur = match (group, is_break) {
        (BlockSoundGroup::Glass, true) => 0.17,
        (BlockSoundGroup::Metal | BlockSoundGroup::Anvil, true) => 0.15,
        (BlockSoundGroup::Slime, true) => 0.14,
        (_, true) => 0.125,
        (_, false) => 0.075,
    };
    let len = (sr_f * dur) as usize;
    let seed = ((group as u64) + 1) * 0x9E37_79B9 ^ if is_break { 0x55AA } else { 0xAA55 };
    let mut noise = SynthNoise::new(seed);
    let mut out = Vec::with_capacity(len);
    let mut lp = 0.0f32;
    let mut prev_n = 0.0f32;
    let mut phase = 0.0f32;
    let decay_scale = if is_break { 1.0 } else { 1.75 };
    let amp = if is_break { 0.60 } else { 0.45 };

    for i in 0..len {
        let t = i as f32 / sr_f;
        let att = smooth_attack(t, 0.0012);
        let raw_n = noise.next_f32();
        let hp = (raw_n - prev_n) * 0.5;
        prev_n = raw_n;

        let sample = match group {
            BlockSoundGroup::Stone | BlockSoundGroup::Anvil => {
                // Rocky crack: sharp transient + mid-low modal knocks.
                lp += 0.32 * (raw_n - lp);
                let rock = (TAU * 185.0 * t).sin() * (-t * 42.0 * decay_scale).exp() * 0.42
                    + (TAU * 365.0 * t).sin() * (-t * 68.0 * decay_scale).exp() * 0.28
                    + (TAU * 710.0 * t).sin() * (-t * 95.0 * decay_scale).exp() * 0.16;
                let grit = lp * (-t * 36.0 * decay_scale).exp() * 0.48;
                (rock + grit) * att * amp
            }
            BlockSoundGroup::Wood => {
                // Hollow wooden thock.
                let body = (TAU * 155.0 * t).sin() * (-t * 34.0 * decay_scale).exp() * 0.52
                    + (TAU * 292.0 * t).sin() * (-t * 52.0 * decay_scale).exp() * 0.34
                    + (TAU * 465.0 * t).sin() * (-t * 85.0 * decay_scale).exp() * 0.16;
                let tap = hp * (-t * 140.0 * decay_scale).exp() * 0.26;
                (body + tap) * att * amp
            }
            BlockSoundGroup::Grass => {
                // Soft foliage rustle + gentle earth thud.
                lp += 0.22 * (raw_n - lp);
                let rustle = (raw_n - lp) * (-t * 28.0 * decay_scale).exp() * 0.42;
                let thud = (TAU * 112.0 * t).sin() * (-t * 50.0 * decay_scale).exp() * 0.35;
                (rustle + thud) * att * amp
            }
            BlockSoundGroup::Gravel => {
                // Multi-grain crunchy gravel bursts.
                lp += 0.38 * (raw_n - lp);
                let grain_mod = 0.55 + 0.45 * (TAU * 52.0 * t).sin().abs();
                let crunch = lp * grain_mod * (-t * 26.0 * decay_scale).exp() * 0.65;
                let earth = (TAU * 125.0 * t).sin() * (-t * 44.0 * decay_scale).exp() * 0.28;
                (crunch + earth) * att * amp
            }
            BlockSoundGroup::Sand => {
                // Sibilant fine-grained hiss.
                let hiss = hp * (-t * 30.0 * decay_scale).exp() * 0.68;
                let soft_base = (TAU * 140.0 * t).sin() * (-t * 65.0 * decay_scale).exp() * 0.16;
                (hiss + soft_base) * att * amp
            }
            BlockSoundGroup::Glass => {
                if is_break {
                    // Crystalline shatter with staggered inharmonic shards.
                    let shards = (TAU * 1840.0 * t).sin() * (-t * 24.0).exp() * 0.28
                        + (TAU * 2710.0 * t).sin() * (-t * 30.0).exp() * 0.26
                        + (TAU * 3890.0 * t).sin() * (-t * 38.0).exp() * 0.22
                        + (TAU * 5240.0 * t).sin() * (-t * 48.0).exp() * 0.18;
                    let sparkle = hp * (-t * 32.0).exp() * 0.40;
                    (shards + sparkle) * att * amp
                } else {
                    // Crisp glassy footstep tap.
                    let tap = (TAU * 1650.0 * t).sin() * (-t * 85.0).exp() * 0.38
                        + (TAU * 2420.0 * t).sin() * (-t * 110.0).exp() * 0.25;
                    (tap + hp * (-t * 120.0).exp() * 0.25) * att * amp
                }
            }
            BlockSoundGroup::Metal => {
                // Bright ringing metallic ping.
                let ping = (TAU * 485.0 * t).sin() * (-t * 22.0 * decay_scale).exp() * 0.36
                    + (TAU * 932.0 * t).sin() * (-t * 30.0 * decay_scale).exp() * 0.30
                    + (TAU * 1560.0 * t).sin() * (-t * 40.0 * decay_scale).exp() * 0.22
                    + (TAU * 2380.0 * t).sin() * (-t * 54.0 * decay_scale).exp() * 0.14;
                (ping + hp * (-t * 140.0).exp() * 0.2) * att * amp
            }
            BlockSoundGroup::Snow => {
                // Crisp powdery snow crunch.
                lp += 0.42 * (raw_n - lp);
                let powder = (lp * 0.6 + hp * 0.4) * (-t * 34.0 * decay_scale).exp() * 0.65;
                powder * smooth_attack(t, 0.004) * amp
            }
            BlockSoundGroup::Cloth => {
                // Soft muffled fabric/wool thump.
                lp += 0.10 * (raw_n - lp);
                let thump = (TAU * 92.0 * t).sin() * (-t * 48.0 * decay_scale).exp() * 0.48;
                (thump + lp * (-t * 38.0 * decay_scale).exp() * 0.45) * smooth_attack(t, 0.003) * amp
            }
            BlockSoundGroup::Ladder => {
                // Crisp wooden rung knock (with quick secondary reflection).
                let t2 = (t - 0.022).max(0.0);
                let hit1 = (TAU * 235.0 * t).sin() * (-t * 72.0).exp();
                let hit2 = if t > 0.022 {
                    (TAU * 280.0 * t2).sin() * (-t2 * 85.0).exp() * 0.55
                } else {
                    0.0
                };
                (hit1 + hit2) * att * amp * 0.8
            }
            BlockSoundGroup::Slime => {
                // Squelchy pitch-bent rubbery pop.
                let freq = 180.0 + 260.0 * (TAU * 9.0 * t).sin().abs();
                phase += TAU * freq / sr_f;
                let squelch = phase.sin() * (-t * 24.0 * decay_scale).exp() * 0.55;
                lp += 0.18 * (raw_n - lp);
                let wet = lp * (-t * 40.0 * decay_scale).exp() * 0.35;
                (squelch + wet) * att * amp
            }
        };
        out.push(sample);
    }
    out
}

#[inline]
fn smooth_attack(t: f32, attack_secs: f32) -> f32 {
    if t >= attack_secs || attack_secs <= 0.0 {
        1.0
    } else {
        (t / attack_secs).clamp(0.0, 1.0)
    }
}

fn apply_end_fade(samples: &mut [f32], fade_len: usize) {
    let n = samples.len();
    let f = fade_len.min(n);
    for i in 0..f {
        let gain = 1.0 - (i as f32 / f as f32);
        samples[n - f + i] *= gain;
    }
}
