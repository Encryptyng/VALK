//! Exact Minecraft 1.8.9 Server-Side Mob AI, 3D A* Pathfinding & Spawning Engine.
//!
//! 1-to-1 Rust implementation of vanilla 1.8.9:
//! - `net.minecraft.pathfinding.PathFinder`, `PathPoint`, `PathEntity`, and
//!   `net.minecraft.world.pathfinder.WalkNodeProcessor`
//! - `net.minecraft.entity.ai.EntityAITasks`, `EntityAISwimming`, `EntityAIPanic`,
//!   `EntityAICreeperSwell`, `EntityAILeapAtTarget`, `EntityAIAttackOnCollide`,
//!   `EntityAIArrowAttack`, `EntityAITempt`, `EntityAIWander`, `EntityAIWatchClosest`,
//!   and `EntityAILookIdle`
//! - `net.minecraft.entity.monster.{EntityZombie, EntitySkeleton, EntityCreeper, EntitySpider, EntityEnderman}`
//! - `net.minecraft.entity.passive.{EntityPig, EntitySheep, EntityCow, EntityChicken, EntityVillager}`
//! - `net.minecraft.world.SpawnerAnimals`, `net.minecraft.entity.EnumCreatureType`, and
//!   `net.minecraft.entity.EntityLiving.despawnEntity`

use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Vanilla 1.8.9 EntityList Mob IDs & Tempt Item IDs
// ---------------------------------------------------------------------------

pub use valkyria_core::entities::{
    MOB_ID_CREEPER, MOB_ID_SKELETON, MOB_ID_SPIDER, MOB_ID_ZOMBIE, MOB_ID_ENDERMAN, MOB_ID_PIG,
    MOB_ID_SHEEP, MOB_ID_COW, MOB_ID_CHICKEN, MOB_ID_VILLAGER,
};

/// Vanilla 1.8.9 numeric item ID for Wheat Seeds (`minecraft:wheat_seeds`, tempts Chicken).
pub const ITEM_ID_WHEAT_SEEDS: u16 = 295;
/// Vanilla 1.8.9 numeric item ID for Wheat (`minecraft:wheat`, tempts Cow & Sheep).
pub const ITEM_ID_WHEAT: u16 = 296;
/// Vanilla 1.8.9 numeric item ID for Carrot (`minecraft:carrot`, tempts Pig).
pub const ITEM_ID_CARROT: u16 = 391;
/// Vanilla 1.8.9 numeric item ID for Carrot on a Stick (`minecraft:carrot_on_a_stick`, tempts Pig).
pub const ITEM_ID_CARROT_ON_A_STICK: u16 = 398;

/// Vanilla 1.8.9 `SpawnerAnimals.MOB_COUNT_DIV` (`17 * 17 = 289`).
pub const MOB_COUNT_DIV: usize = 289;

/// Vanilla 1.8.9 overworld `WorldProvider.generateLightBrightnessTable` values for light levels `0..=15`.
///
/// Formula: `f1 = 1.0 - (i as f32) / 15.0; table[i] = (1.0 - f1) / (f1 * 3.0 + 1.0)`.
/// Note that `light >= 12` gives brightness `>= 0.5` (`table[11] = 0.464`, `table[12] = 0.5625`).
pub const VANILLA_LIGHT_BRIGHTNESS_TABLE: [f32; 16] = [
    0.0,
    0.017_543_86,
    0.037_037_037,
    0.058_823_53,
    0.083_333_336,
    0.111_111_11,
    0.142_857_15,
    0.179_487_18,
    0.222_222_22,
    0.272_727_28,
    0.333_333_34,
    0.407_407_4,
    0.5,
    0.619_047_64,
    0.777_777_8,
    1.0,
];

/// Vanilla 1.8.9 living entity vertical gravity per tick (`EntityLivingBase.moveEntityWithHeading`).
pub const VANILLA_GRAVITY: f64 = 0.08;
/// Vanilla 1.8.9 vertical air drag per tick (`motionY *= 0.9800000190734863`).
pub const VANILLA_DRAG_Y: f64 = 0.980_000_019_073_486_3;
/// Vanilla 1.8.9 jump velocity (`EntityLivingBase.getJumpUpwardsMotion`: `0.42F`).
pub const VANILLA_JUMP_VELOCITY: f64 = 0.42;

const PIG_TEMPT_ITEMS: &[u16] = &[ITEM_ID_CARROT, ITEM_ID_CARROT_ON_A_STICK];
const WHEAT_TEMPT_ITEMS: &[u16] = &[ITEM_ID_WHEAT];
const CHICKEN_TEMPT_ITEMS: &[u16] = &[ITEM_ID_WHEAT_SEEDS];
const NO_TEMPT_ITEMS: &[u16] = &[];

// ---------------------------------------------------------------------------
// Deterministic Xorshift64* PRNG (self-contained, zero external deps)
// ---------------------------------------------------------------------------

#[inline]
fn next_u64(state: &mut u64) -> u64 {
    let mut x = if *state == 0 {
        0x9E37_79B9_7F4A_7C15
    } else {
        *state
    };
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

#[inline]
fn next_u32(state: &mut u64) -> u32 {
    (next_u64(state) >> 32) as u32
}

#[inline]
fn next_int(state: &mut u64, bound: u32) -> u32 {
    if bound <= 1 {
        return 0;
    }
    next_u32(state) % bound
}

#[inline]
fn next_f32(state: &mut u64) -> f32 {
    ((next_u64(state) >> 40) as f32) / ((1u32 << 24) as f32)
}

#[inline]
fn next_f64(state: &mut u64) -> f64 {
    ((next_u64(state) >> 11) as f64) / ((1u64 << 53) as f64)
}

#[inline]
fn next_gaussian(state: &mut u64) -> f64 {
    loop {
        let v1 = 2.0 * next_f64(state) - 1.0;
        let v2 = 2.0 * next_f64(state) - 1.0;
        let s = v1 * v1 + v2 * v2;
        if s < 1.0 && s != 0.0 {
            let mult = (-2.0 * s.ln() / s).sqrt();
            return v1 * mult;
        }
    }
}

#[inline]
fn wrap_angle_deg(mut deg: f32) -> f32 {
    if !deg.is_finite() {
        return 0.0;
    }
    while deg < -180.0 {
        deg += 360.0;
    }
    while deg >= 180.0 {
        deg -= 360.0;
    }
    deg
}

#[inline]
fn update_rotation(current: f32, target: f32, max_step: f32) -> f32 {
    let delta = wrap_angle_deg(target - current).clamp(-max_step, max_step);
    wrap_angle_deg(current + delta)
}

// ===========================================================================
// 1. 3D Grid A* Pathfinding (Vanilla 1.8.9 PathFinder + WalkNodeProcessor)
// ===========================================================================

/// Block traversability classification matching vanilla 1.8.9 `WalkNodeProcessor.func_176170_a`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathBlockKind {
    /// Passable air or non-colliding foliage (tall grass, flowers, torches, etc.).
    Air,
    /// Full or solid movement-blocking block that mobs can stand on top of.
    Solid,
    /// Flowing or still water (`Blocks.water`, `Blocks.flowing_water`).
    Water,
    /// Damaging hazard avoided by pathfinding: lava, fire, or cactus.
    Hazard,
    /// Tall collision block (`BlockFence`, `BlockFenceGate`, `BlockWall`) that cannot be stepped over.
    FenceOrWall,
    /// Wooden door (`BlockDoor` with `Material.wood`).
    Door { open: bool },
    /// Trapdoor (`Blocks.trapdoor`, `Blocks.iron_trapdoor`).
    Trapdoor { open: bool },
    /// Minecart rail (`BlockRailBase`): returns `-3` in `WalkNodeProcessor` unless already on a rail.
    Rail,
}

impl PathBlockKind {
    /// Returns `true` if a mob can stand on top of this block.
    #[inline]
    pub const fn is_solid_support(self) -> bool {
        matches!(self, Self::Solid | Self::FenceOrWall)
    }

    /// Returns `true` if this block physically obstructs entity movement.
    #[inline]
    pub const fn blocks_movement(self) -> bool {
        matches!(
            self,
            Self::Solid
                | Self::FenceOrWall
                | Self::Door { open: false }
                | Self::Trapdoor { open: false }
        )
    }
}

/// Read-only world block query interface for 3D grid A* pathfinding.
pub trait PathWorld {
    /// Classify the block at integer world coordinate `(x, y, z)`.
    fn path_block_at(&self, x: i32, y: i32, z: i32) -> PathBlockKind;
}

/// A single 3D grid waypoint in an A* path, matching vanilla 1.8.9 `PathPoint`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathNode {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Accumulated path cost from start (`totalPathDistance`).
    pub g: f32,
    /// Estimated heuristic cost to target (`distanceToNext`).
    pub h: f32,
    /// Total priority score `g + h` (`distanceToTarget`).
    pub f: f32,
}

impl PathNode {
    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self {
            x,
            y,
            z,
            g: 0.0,
            h: 0.0,
            f: 0.0,
        }
    }

    /// Integer block coordinate `[x, y, z]`.
    #[inline]
    pub const fn coords(&self) -> [i32; 3] {
        [self.x, self.y, self.z]
    }

    /// World-space center of the waypoint's block floor `[x + 0.5, y, z + 0.5]`.
    #[inline]
    pub fn center_pos(&self) -> [f64; 3] {
        [self.x as f64 + 0.5, self.y as f64, self.z as f64 + 0.5]
    }

    /// Exact vanilla 1.8.9 `PathPoint.makeHash(x, y, z)`.
    #[inline]
    pub const fn make_hash(x: i32, y: i32, z: i32) -> i32 {
        (y & 0xFF)
            | ((x & 32767) << 8)
            | ((z & 32767) << 24)
            | (if x < 0 { i32::MIN } else { 0 })
            | (if z < 0 { 32768 } else { 0 })
    }

    /// Squared 3D Euclidean distance to another `PathNode` (`PathPoint.distanceToSquared`).
    #[inline]
    pub fn distance_to_sq(&self, other: &Self) -> f32 {
        let dx = (other.x - self.x) as f32;
        let dy = (other.y - self.y) as f32;
        let dz = (other.z - self.z) as f32;
        dx * dx + dy * dy + dz * dz
    }

    /// 3D Euclidean distance to another `PathNode` (`PathPoint.distanceTo`).
    #[inline]
    pub fn distance_to(&self, other: &Self) -> f32 {
        self.distance_to_sq(other).sqrt()
    }
}

/// Ordered sequence of 3D waypoints produced by [`PathFinder`], matching `PathEntity`.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub nodes: Vec<PathNode>,
    pub current_index: usize,
    /// `true` if the path reached the exact goal node; `false` if it is a partial closest-approach path.
    pub reached_goal: bool,
}

impl Path {
    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[inline]
    pub fn is_finished(&self) -> bool {
        self.current_index >= self.nodes.len()
    }

    #[inline]
    pub fn current_node(&self) -> Option<&PathNode> {
        self.nodes.get(self.current_index)
    }

    #[inline]
    pub fn final_node(&self) -> Option<&PathNode> {
        self.nodes.last()
    }

    #[inline]
    pub fn advance(&mut self) {
        if self.current_index < self.nodes.len() {
            self.current_index += 1;
        }
    }

    /// Collect all waypoint block coordinates as `Vec<[i32; 3]>`.
    pub fn coords(&self) -> Vec<[i32; 3]> {
        self.nodes.iter().map(PathNode::coords).collect()
    }
}

/// Configuration for [`PathFinder`], matching `NodeProcessor` + `WalkNodeProcessor` parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathFinderConfig {
    /// Entity hitbox width in blocks (used for `floor(width + 1.0)` clearance).
    pub entity_width: f32,
    /// Entity hitbox height in blocks (used for `floor(height + 1.0)` clearance).
    pub entity_height: f32,
    /// Maximum safe drop height in blocks (`Entity.getMaxFallHeight`, default `3`).
    pub max_fall_height: i32,
    /// Maximum search range in blocks (typically `follow_range`).
    pub max_distance: f32,
    /// Hard cap on A* expanded nodes to keep worst-case CPU time bounded.
    pub max_nodes: usize,
    /// Whether the mob can swim upward to the water surface (`WalkNodeProcessor.canSwim`).
    pub can_swim: bool,
    /// Whether the mob avoids entering water (`WalkNodeProcessor.avoidsWater`).
    pub avoids_water: bool,
    /// Whether the mob can path through wooden doors (`WalkNodeProcessor.canEnterDoors`).
    pub can_enter_doors: bool,
    /// Whether the mob can break closed wooden doors (`WalkNodeProcessor.canBreakDoors`).
    pub can_break_doors: bool,
    /// Lower world Y bound (`0` in Minecraft 1.8.9).
    pub min_y: i32,
}

impl Default for PathFinderConfig {
    fn default() -> Self {
        Self {
            entity_width: 0.6,
            entity_height: 1.95,
            max_fall_height: 3,
            max_distance: 32.0,
            max_nodes: 512,
            can_swim: true,
            avoids_water: false,
            can_enter_doors: false,
            can_break_doors: false,
            min_y: 0,
        }
    }
}

/// Indexed frontier matching Path.sortBack and Path.sortForward. Equal
/// costs stay in place on insertion. During removal a tie between children
/// selects the right child. Decreasing a key must not add a duplicate node.
#[derive(Default)]
struct PathFrontier {
    heap: Vec<usize>,
}

impl PathFrontier {
    fn insert_or_decrease(&mut self, node: usize, arena: &mut [ArenaNode]) {
        let mut slot = arena[node].heap_slot;
        if slot == usize::MAX {
            slot = self.heap.len();
            self.heap.push(node);
        }
        let cost = arena[node].f;
        while slot > 0 {
            let parent = (slot - 1) / 2;
            let other = self.heap[parent];
            if cost >= arena[other].f {
                break;
            }
            self.heap[slot] = other;
            arena[other].heap_slot = slot;
            slot = parent;
        }
        self.heap[slot] = node;
        arena[node].heap_slot = slot;
    }

    fn remove_min(&mut self, arena: &mut [ArenaNode]) -> Option<usize> {
        if self.heap.is_empty() {
            return None;
        }
        let removed = self.heap.swap_remove(0);
        arena[removed].heap_slot = usize::MAX;
        if let Some(&node) = self.heap.first() {
            let mut slot = 0;
            let cost = arena[node].f;
            while 2 * slot + 1 < self.heap.len() {
                let left = 2 * slot + 1;
                let right = left + 1;
                let child = if right < self.heap.len()
                    && arena[self.heap[right]].f <= arena[self.heap[left]].f
                {
                    right
                } else {
                    left
                };
                let other = self.heap[child];
                if arena[other].f >= cost {
                    break;
                }
                self.heap[slot] = other;
                arena[other].heap_slot = slot;
                slot = child;
            }
            self.heap[slot] = node;
            arena[node].heap_slot = slot;
        }
        Some(removed)
    }
}

#[derive(Debug, Clone, Copy)]
struct ArenaNode {
    x: i32,
    y: i32,
    z: i32,
    g: f32,
    h: f32,
    f: f32,
    parent: Option<usize>,
    visited: bool,
    heap_slot: usize,
}

impl ArenaNode {
    #[inline]
    fn to_path_node(self) -> PathNode {
        PathNode {
            x: self.x,
            y: self.y,
            z: self.z,
            g: self.g,
            h: self.h,
            f: self.f,
        }
    }

    #[inline]
    fn distance_sq_to_coords(self, tx: i32, ty: i32, tz: i32) -> f32 {
        let dx = (tx - self.x) as f32;
        let dy = (ty - self.y) as f32;
        let dz = (tz - self.z) as f32;
        dx * dx + dy * dy + dz * dz
    }
}

/// Vanilla 1.8.9 3D grid A* pathfinder combining `PathFinder` and `WalkNodeProcessor`.
#[derive(Debug, Clone)]
pub struct PathFinder {
    pub config: PathFinderConfig,
}

impl PathFinder {
    pub fn new(config: PathFinderConfig) -> Self {
        Self { config }
    }

    /// Create a pathfinder configured for a mob of given `(width, height)` and `max_distance`.
    pub fn for_mob(width: f32, height: f32, max_distance: f32) -> Self {
        Self::new(PathFinderConfig {
            entity_width: width,
            entity_height: height,
            max_distance,
            ..PathFinderConfig::default()
        })
    }

    /// Compute a path between continuous world coordinates, matching `WalkNodeProcessor.getPathPointTo`
    /// and `getPathPointToCoords`.
    pub fn find_path_coords(
        &self,
        world: &dyn PathWorld,
        start_pos: [f64; 3],
        goal_pos: [f64; 3],
        start_in_water: bool,
        start_in_lava: bool,
    ) -> Option<Path> {
        let corner_shift = f64::from(self.config.entity_width * 0.5);
        let sx = (start_pos[0] - corner_shift).floor() as i32;
        let sy = if self.config.can_swim && start_in_water {
            let mut y = start_pos[1].floor() as i32;
            let cx = start_pos[0].floor() as i32;
            let cz = start_pos[2].floor() as i32;
            let mut guard = 0;
            while world.path_block_at(cx, y, cz) == PathBlockKind::Water && guard < 32 {
                y += 1;
                guard += 1;
            }
            y
        } else {
            (start_pos[1] + 0.5).floor() as i32
        };
        let sz = (start_pos[2] - corner_shift).floor() as i32;

        let gx = (goal_pos[0] - corner_shift).floor() as i32;
        let gy = goal_pos[1].floor() as i32;
        let gz = (goal_pos[2] - corner_shift).floor() as i32;

        let feet = start_pos.map(|v| v.floor() as i32);
        self.search(world, [sx, sy, sz], [gx, gy, gz], feet, start_in_water, start_in_lava)
    }

    /// Compute a 3D A* path from integer `start` to `goal`.
    ///
    /// Follows exact vanilla 1.8.9 `WalkNodeProcessor`:
    /// - Cardinal 4-connected neighbors: `+Z`, `-X`, `+X`, `-Z`.
    /// - 1-block step-up (`y + 1`) if head clearance at `(cur.x, cur.y + 1, cur.z)` is clear and
    ///   neighbor is not a fence/wall (`-3`), trapdoor (`-4`), or hazard (`-2`).
    /// - Safe drop down to `config.max_fall_height` blocks (default `3`), rejecting drops onto
    ///   hazards (`-2`) or water when `avoids_water` is active (`-1`).
    /// - Clearance volume `(floor(width + 1), floor(height + 1), floor(width + 1))`.
    /// - Caps expanded nodes at `config.max_nodes` and total path length at `config.max_distance * 2.0`.
    pub fn find_path(
        &self,
        world: &dyn PathWorld,
        start: [i32; 3],
        goal: [i32; 3],
        start_in_water: bool,
        start_in_lava: bool,
    ) -> Option<Path> {
        self.search(world, start, goal, start, start_in_water, start_in_lava)
    }

    fn search(
        &self,
        world: &dyn PathWorld,
        start: [i32; 3],
        goal: [i32; 3],
        feet: [i32; 3],
        start_in_water: bool,
        start_in_lava: bool,
    ) -> Option<Path> {
        let size_x = (self.config.entity_width + 1.0).floor().max(1.0) as i32;
        let size_y = (self.config.entity_height + 1.0).floor().max(1.0) as i32;
        let size_z = size_x;

        // Vanilla WalkNodeProcessor.getPathPointTo: temporarily disables avoidsWater while swimming out.
        let avoids_water = if self.config.can_swim && start_in_water {
            false
        } else {
            self.config.avoids_water
        };
        // Exact vanilla WalkNodeProcessor.java:184-188: mobs refuse to path over rails unless
        // already standing on/above a rail block!
        let start_on_rail = world.path_block_at(feet[0], feet[1], feet[2]) == PathBlockKind::Rail
            || world.path_block_at(feet[0], feet[1] - 1, feet[2]) == PathBlockKind::Rail;

        let mut arena: Vec<ArenaNode> = Vec::with_capacity(64);
        let mut coord_to_idx: HashMap<[i32; 3], usize> = HashMap::with_capacity(64);
        let mut open = PathFrontier { heap: Vec::with_capacity(64) };

        let start_node = ArenaNode {
            x: start[0],
            y: start[1],
            z: start[2],
            g: 0.0,
            h: Self::squared_distance(start, goal),
            f: Self::squared_distance(start, goal),
            parent: None,
            visited: false,
            heap_slot: usize::MAX,
        };
        arena.push(start_node);
        coord_to_idx.insert(start, 0);
        open.insert_or_decrease(0, &mut arena);

        let mut best_idx = 0usize;
        let mut best_dist_sq = start_node.distance_sq_to_coords(goal[0], goal[1], goal[2]);
        let mut expanded = 0usize;
        let max_g = self.config.max_distance * 2.0;

        // Exact vanilla WalkNodeProcessor neighbor order: +Z, -X, +X, -Z.
        const CARDINALS: [(i32, i32); 4] = [(0, 1), (-1, 0), (1, 0), (0, -1)];

        while let Some(node_idx) = open.remove_min(&mut arena) {
            let cur = arena[node_idx];
            if cur.x == goal[0] && cur.y == goal[1] && cur.z == goal[2] {
                return Some(Self::reconstruct_path(&arena, node_idx, true));
            }

            let cur_dist_sq = cur.distance_sq_to_coords(goal[0], goal[1], goal[2]);
            if cur_dist_sq < best_dist_sq {
                best_dist_sq = cur_dist_sq;
                best_idx = node_idx;
            }

            arena[node_idx].visited = true;
            expanded += 1;
            if expanded >= self.config.max_nodes {
                break;
            }

            // Headroom check for stepping up 1 block (WalkNodeProcessor.findPathOptions line 67).
            let step_up = if self.vertical_offset(
                world,
                cur.x,
                cur.y + 1,
                cur.z,
                size_x,
                size_y,
                size_z,
                avoids_water,
                start_in_lava,
                start_on_rail,
            ) == 1
            {
                1
            } else {
                0
            };

            for (dx, dz) in CARDINALS {
                let nx = cur.x + dx;
                let nz = cur.z + dz;
                let Some(next_coords) = self.get_safe_point(
                    world,
                    nx,
                    cur.y,
                    nz,
                    step_up,
                    size_x,
                    size_y,
                    size_z,
                    avoids_water,
                    start_in_lava,
                    start_on_rail,
                ) else {
                    continue;
                };

                // The range test uses Euclidean distance, but both the
                // edge weight and the heuristic use distanceToSquared.
                let h = Self::squared_distance(next_coords, goal);
                if h.sqrt() >= self.config.max_distance {
                    continue;
                }

                let step_cost = cur.distance_sq_to_coords(next_coords[0], next_coords[1], next_coords[2]);
                let tentative_g = cur.g + step_cost;
                if tentative_g >= max_g {
                    continue;
                }

                let next_idx = if let Some(&existing) = coord_to_idx.get(&next_coords) {
                    if arena[existing].visited || tentative_g >= arena[existing].g {
                        continue;
                    }
                    arena[existing].parent = Some(node_idx);
                    arena[existing].g = tentative_g;
                    arena[existing].f = tentative_g + h;
                    existing
                } else {
                    let idx = arena.len();
                    arena.push(ArenaNode {
                        x: next_coords[0],
                        y: next_coords[1],
                        z: next_coords[2],
                        g: tentative_g,
                        h,
                        f: tentative_g + h,
                        parent: Some(node_idx),
                        visited: false,
                        heap_slot: usize::MAX,
                    });
                    coord_to_idx.insert(next_coords, idx);
                    idx
                };

                open.insert_or_decrease(next_idx, &mut arena);
            }
        }

        if best_idx == 0 {
            None
        } else {
            Some(Self::reconstruct_path(&arena, best_idx, false))
        }
    }

    #[inline]
    fn squared_distance(a: [i32; 3], b: [i32; 3]) -> f32 {
        let dx = (b[0] - a[0]) as f32;
        let dy = (b[1] - a[1]) as f32;
        let dz = (b[2] - a[2]) as f32;
        dx * dx + dy * dy + dz * dz
    }

    fn reconstruct_path(arena: &[ArenaNode], end_idx: usize, reached_goal: bool) -> Path {
        let mut nodes = Vec::new();
        let mut cur = Some(end_idx);
        while let Some(idx) = cur {
            nodes.push(arena[idx].to_path_node());
            cur = arena[idx].parent;
        }
        nodes.reverse();
        Path {
            nodes,
            current_index: 0,
            reached_goal,
        }
    }

    /// Exact vanilla 1.8.9 `WalkNodeProcessor.getSafePoint`.
    #[allow(clippy::too_many_arguments)]
    fn get_safe_point(
        &self,
        world: &dyn PathWorld,
        x: i32,
        mut y: i32,
        z: i32,
        step_up: i32,
        size_x: i32,
        size_y: i32,
        size_z: i32,
        avoids_water: bool,
        in_lava: bool,
        start_on_rail: bool,
    ) -> Option<[i32; 3]> {
        let mut candidate: Option<[i32; 3]> = None;
        let offset = self.vertical_offset(
            world,
            x,
            y,
            z,
            size_x,
            size_y,
            size_z,
            avoids_water,
            in_lava,
            start_on_rail,
        );

        // Swim node (water when !avoids_water, or closed trapdoor).
        if offset == 2 {
            return Some([x, y, z]);
        }

        if offset == 1 {
            candidate = Some([x, y, z]);
        }

        // Attempt 1-block ledge step-up if blocked by normal solid (not fence/rail -3, trapdoor -4, hazard -2).
        if candidate.is_none()
            && step_up > 0
            && offset != -3
            && offset != -4
            && offset != -2
            && self.vertical_offset(
                world,
                x,
                y + step_up,
                z,
                size_x,
                size_y,
                size_z,
                avoids_water,
                in_lava,
                start_on_rail,
            ) == 1
        {
            y += step_up;
            candidate = Some([x, y, z]);
        }

        if candidate.is_some() {
            let mut fall_dist = 0i32;
            let mut below_offset = 0i32;

            while y > self.config.min_y {
                below_offset = self.vertical_offset(
                    world,
                    x,
                    y - 1,
                    z,
                    size_x,
                    size_y,
                    size_z,
                    avoids_water,
                    in_lava,
                    start_on_rail,
                );

                if avoids_water && below_offset == -1 {
                    return None;
                }

                if below_offset != 1 {
                    break;
                }

                if fall_dist >= self.config.max_fall_height {
                    return None;
                }
                fall_dist += 1;

                y -= 1;
                if y <= self.config.min_y {
                    return None;
                }
                candidate = Some([x, y, z]);
            }

            // Never drop onto lava, fire, or cactus!
            if below_offset == -2 {
                return None;
            }
        }

        candidate
    }

    /// Exact vanilla 1.8.9 `WalkNodeProcessor.func_176170_a` clearance check.
    ///
    /// Return codes match vanilla:
    /// - `2`: passable water (when `!avoids_water`) or closed trapdoor (`BlockTrapDoor.isPassable == !OPEN`)
    /// - `1`: completely clear passable air
    /// - `0`: blocked by normal solid block (can attempt step-up)
    /// - `-1`: water when `avoids_water` is true
    /// - `-2`: hazard (lava / fire / cactus)
    /// - `-3`: fence / wall / rail (when not starting on rail): blocked AND cannot step over
    /// - `-4`: open trapdoor (`!isPassable`)
    #[allow(clippy::too_many_arguments)]
    fn vertical_offset(
        &self,
        world: &dyn PathWorld,
        x: i32,
        y: i32,
        z: i32,
        size_x: i32,
        size_y: i32,
        size_z: i32,
        avoids_water: bool,
        in_lava: bool,
        start_on_rail: bool,
    ) -> i32 {
        let mut in_water_or_trapdoor = false;

        for bx in x..(x + size_x) {
            for by in y..(y + size_y) {
                for bz in z..(z + size_z) {
                    match world.path_block_at(bx, by, bz) {
                        PathBlockKind::Air => {}
                        PathBlockKind::Water => {
                            if avoids_water {
                                return -1;
                            }
                            in_water_or_trapdoor = true;
                        }
                        PathBlockKind::Hazard => {
                            if !in_lava {
                                return -2;
                            }
                        }
                        PathBlockKind::FenceOrWall => {
                            return -3;
                        }
                        PathBlockKind::Rail => {
                            if !start_on_rail {
                                return -3;
                            }
                        }
                        PathBlockKind::Trapdoor { open } => {
                            // Exact vanilla `BlockTrapDoor.isPassable` (`!OPEN`) + `WalkNodeProcessor.java:170-196`:
                            // closed trapdoor (`!open`) is passable (`var11 = true -> 2`); open trapdoor returns `-4`!
                            if !open {
                                in_water_or_trapdoor = true;
                            } else {
                                return -4;
                            }
                        }
                        PathBlockKind::Door { open } => {
                            if !open {
                                if !self.config.can_enter_doors && !self.config.can_break_doors {
                                    return 0;
                                }
                            }
                        }
                        PathBlockKind::Solid => {
                            return 0;
                        }
                    }
                }
            }
        }

        if in_water_or_trapdoor { 2 } else { 1 }
    }
}

// ===========================================================================
// 2. Vanilla Mutex-Bitmask AI Task Scheduler (EntityAITasks)
// ===========================================================================

/// Vanilla 1.8.9 `EntityAIBase` mutex bitmask flags (`MOVE = 1`, `LOOK = 2`, `SWIM = 4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AiMutexFlags(pub u8);

impl AiMutexFlags {
    pub const NONE: u8 = 0;
    /// Bit 0 (`1`): movement / navigation control (`Wander`, `Panic`, `CreeperSwell`, etc.).
    pub const MOVE: u8 = 1;
    /// Bit 1 (`2`): head / look direction control (`WatchClosest`, etc.).
    pub const LOOK: u8 = 2;
    /// Bit 2 (`4`): swimming / jumping control (`Swimming`, `LeapAtTarget`).
    pub const SWIM: u8 = 4;
    /// Combined `MOVE | LOOK` (`3`: `AttackOnCollide`, `ArrowAttack`, `Tempt`, `LookIdle`).
    pub const MOVE_LOOK: u8 = Self::MOVE | Self::LOOK;
    /// Combined `MOVE | SWIM` (`5`: `LeapAtTarget`).
    pub const MOVE_SWIM: u8 = Self::MOVE | Self::SWIM;

    #[inline]
    pub const fn new(bits: u8) -> Self {
        Self(bits)
    }

    #[inline]
    pub const fn bits(self) -> u8 {
        self.0
    }

    #[inline]
    pub const fn contains(self, other: u8) -> bool {
        (self.0 & other) == other
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    #[inline]
    pub const fn is_compatible(self, other: Self) -> bool {
        (self.0 & other.0) == 0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Vanilla 1.8.9 AI goal variants with exact mutex bitmasks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AiGoalKind {
    /// `EntityAISwimming` (mutex `SWIM = 4`).
    Swim,
    /// `EntityAICreeperSwell` (mutex `MOVE = 1`).
    CreeperSwell,
    /// `EntityAIPanic` (mutex `MOVE = 1`).
    Panic { speed_mult: f64 },
    /// `EntityAILeapAtTarget` (mutex `MOVE | SWIM = 5`).
    LeapAtTarget { leap_motion_y: f64 },
    /// `EntityAIAttackOnCollide` (mutex `MOVE | LOOK = 3`).
    AttackOnCollide { speed_mult: f64, long_memory: bool },
    /// `EntityAIArrowAttack` (mutex `MOVE | LOOK = 3`).
    ArrowAttack {
        speed_mult: f64,
        min_cooldown: u32,
        max_cooldown: u32,
        max_range: f32,
    },
    /// `EntityAITempt` (mutex `MOVE | LOOK = 3`).
    Tempt {
        speed_mult: f64,
        tempt_items: &'static [u16],
        scared_by_movement: bool,
    },
    /// `EntityAIWander` (mutex `MOVE = 1`, default `execution_chance = 120`).
    Wander {
        speed_mult: f64,
        execution_chance: u32,
    },
    /// `EntityAIWatchClosest` (mutex `LOOK = 2`).
    WatchClosest { max_distance: f32, chance: f32 },
    /// `EntityAILookIdle` (mutex `MOVE | LOOK = 3`).
    LookIdle,
    /// `EntityEnderman.AIFindPlayer` stare freeze/aggro (mutex `LOOK = 2`).
    EndermanStare,
    /// Custom/test goal with explicit `id`, `mutex_bits`, and `interruptible` flag.
    Custom {
        id: u16,
        mutex_bits: u8,
        interruptible: bool,
    },
}

impl AiGoalKind {
    /// Exact vanilla 1.8.9 `EntityAIBase.getMutexBits()` value.
    #[inline]
    pub const fn mutex_bits(&self) -> u8 {
        match *self {
            Self::Swim => AiMutexFlags::SWIM,
            Self::CreeperSwell => AiMutexFlags::MOVE,
            Self::Panic { .. } => AiMutexFlags::MOVE,
            Self::LeapAtTarget { .. } => AiMutexFlags::MOVE_SWIM,
            Self::AttackOnCollide { .. } => AiMutexFlags::MOVE_LOOK,
            Self::ArrowAttack { .. } => AiMutexFlags::MOVE_LOOK,
            Self::Tempt { .. } => AiMutexFlags::MOVE_LOOK,
            Self::Wander { .. } => AiMutexFlags::MOVE,
            Self::WatchClosest { .. } => AiMutexFlags::LOOK,
            Self::LookIdle => AiMutexFlags::MOVE_LOOK,
            Self::EndermanStare => AiMutexFlags::LOOK,
            Self::Custom { mutex_bits, .. } => mutex_bits,
        }
    }

    /// Exact vanilla 1.8.9 `EntityAIBase.isInterruptible()` value (default `true`).
    #[inline]
    pub const fn is_interruptible(&self) -> bool {
        match *self {
            Self::Custom { interruptible, .. } => interruptible,
            _ => true,
        }
    }
}

/// One scheduled entry in [`EntityAiTasks`], matching `EntityAITasks.EntityAITaskEntry`.
#[derive(Debug, Clone, PartialEq)]
pub struct AiTaskEntry {
    /// Lower numeric value = higher priority (exact vanilla 1.8.9 ordering).
    pub priority: i32,
    pub goal: AiGoalKind,
    pub mutex_bits: u8,
    pub interruptible: bool,
    /// Whether this task is currently in `executingTaskEntries`.
    pub active: bool,
}

impl AiTaskEntry {
    pub const fn new(priority: i32, goal: AiGoalKind) -> Self {
        Self {
            priority,
            mutex_bits: goal.mutex_bits(),
            interruptible: goal.is_interruptible(),
            goal,
            active: false,
        }
    }
}

/// Lifecycle callbacks invoked by [`EntityAiTasks::on_update_tasks`], matching `EntityAIBase`.
pub trait AiTaskLifecycle {
    fn should_execute(&mut self, idx: usize, goal: &AiGoalKind) -> bool;
    fn continue_executing(&mut self, idx: usize, goal: &AiGoalKind) -> bool;
    fn start_executing(&mut self, idx: usize, goal: &AiGoalKind);
    fn reset_task(&mut self, idx: usize, goal: &AiGoalKind);
    fn update_task(&mut self, idx: usize, goal: &AiGoalKind);
}

/// Vanilla 1.8.9 `EntityAITasks` mutex-bitmask task scheduler.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityAiTasks {
    pub entries: Vec<AiTaskEntry>,
    pub tick_count: u64,
    /// Goal-setup interval in ticks (exact vanilla default: `3`).
    pub tick_rate: u64,
}

impl Default for EntityAiTasks {
    fn default() -> Self {
        Self::new()
    }
}

impl EntityAiTasks {
    /// Create a new empty scheduler with vanilla `tick_rate = 3`.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            tick_count: 0,
            tick_rate: 3,
        }
    }

    /// Create a scheduler with an explicit `tick_rate` (clamped to `>= 1`).
    pub fn with_tick_rate(tick_rate: u64) -> Self {
        Self {
            entries: Vec::new(),
            tick_count: 0,
            tick_rate: tick_rate.max(1),
        }
    }

    /// Register a task at `priority` (lower number = higher priority), keeping entries sorted
    /// stably by priority so higher-priority tasks evaluate before lower-priority tasks.
    pub fn add_task(&mut self, priority: i32, goal: AiGoalKind) {
        let entry = AiTaskEntry::new(priority, goal);
        let insert_pos = self
            .entries
            .iter()
            .position(|existing| existing.priority > priority)
            .unwrap_or(self.entries.len());
        self.entries.insert(insert_pos, entry);
    }

    /// Remove all tasks matching `predicate`, invoking `reset_task` if any were active.
    pub fn remove_tasks_where<F>(&mut self, mut predicate: F, lifecycle: Option<&mut dyn AiTaskLifecycle>)
    where
        F: FnMut(&AiTaskEntry) -> bool,
    {
        if let Some(lc) = lifecycle {
            for (idx, entry) in self.entries.iter().enumerate() {
                if entry.active && predicate(entry) {
                    lc.reset_task(idx, &entry.goal);
                }
            }
        }
        self.entries.retain(|entry| !predicate(entry));
    }

    /// Exact vanilla `EntityAITasks.areTasksCompatible`: `(a & b) == 0`.
    #[inline]
    pub const fn are_tasks_compatible(mutex_a: u8, mutex_b: u8) -> bool {
        (mutex_a & mutex_b) == 0
    }

    /// Exact vanilla `EntityAITasks.canUse(entry)`.
    ///
    /// Checks `entries[idx]` against every other currently active entry:
    /// - If `entry.priority >= other.priority` (equal or lower priority): blocked if mutex bits collide.
    /// - If `entry.priority < other.priority` (higher priority): blocked only if `!other.interruptible`.
    pub fn can_use(&self, idx: usize) -> bool {
        let Some(entry) = self.entries.get(idx) else {
            return false;
        };
        for (other_idx, other) in self.entries.iter().enumerate() {
            if other_idx == idx || !other.active {
                continue;
            }
            if entry.priority >= other.priority {
                if !Self::are_tasks_compatible(entry.mutex_bits, other.mutex_bits) {
                    return false;
                }
            } else if !other.interruptible {
                return false;
            }
        }
        true
    }

    /// Returns `true` if any currently active task satisfies `predicate`.
    pub fn has_active_goal<F>(&self, mut predicate: F) -> bool
    where
        F: FnMut(&AiGoalKind) -> bool,
    {
        self.entries.iter().any(|e| e.active && predicate(&e.goal))
    }

    /// Exact vanilla 1.8.9 `EntityAITasks.onUpdateTasks()`.
    ///
    /// - Every `tick_rate` ticks (`tick_count % tick_rate == 0`):
    ///   - For each entry:
    ///     - If active: keep running if `can_use && continue_executing`; otherwise `reset_task` & deactivate.
    ///     - If not active: if `can_use && should_execute`, call `start_executing` & activate.
    /// - On intermediate ticks:
    ///   - For each active entry: if `!continue_executing`, call `reset_task` & deactivate.
    /// - Finally, call `update_task` on every active entry.
    pub fn on_update_tasks(&mut self, lifecycle: &mut dyn AiTaskLifecycle) {
        let rate = self.tick_rate.max(1);
        let setup_tick = self.tick_count % rate == 0;
        self.tick_count = self.tick_count.wrapping_add(1);

        if setup_tick {
            let len = self.entries.len();
            for idx in 0..len {
                let goal = self.entries[idx].goal;
                if self.entries[idx].active {
                    if self.can_use(idx) && lifecycle.continue_executing(idx, &goal) {
                        continue;
                    }
                    lifecycle.reset_task(idx, &goal);
                    self.entries[idx].active = false;
                }

                if self.can_use(idx) && lifecycle.should_execute(idx, &goal) {
                    lifecycle.start_executing(idx, &goal);
                    self.entries[idx].active = true;
                }
            }
        } else {
            let len = self.entries.len();
            for idx in 0..len {
                if !self.entries[idx].active {
                    continue;
                }
                let goal = self.entries[idx].goal;
                if !lifecycle.continue_executing(idx, &goal) {
                    lifecycle.reset_task(idx, &goal);
                    self.entries[idx].active = false;
                }
            }
        }

        let len = self.entries.len();
        for idx in 0..len {
            if self.entries[idx].active {
                let goal = self.entries[idx].goal;
                lifecycle.update_task(idx, &goal);
            }
        }
    }
}

// ===========================================================================
// 3. Server-Side Mob Agent & Exact 1.8.9 Behaviors
// ===========================================================================

/// Vanilla 1.8.9 creature spawning categories (`EnumCreatureType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MobCategory {
    /// `EnumCreatureType.MONSTER` (cap `70`).
    Hostile,
    /// `EnumCreatureType.CREATURE` (cap `10`).
    Creature,
    /// `EnumCreatureType.AMBIENT` (cap `15`).
    Ambient,
    /// `EnumCreatureType.WATER_CREATURE` (cap `5`).
    Water,
}

impl MobCategory {
    /// Exact vanilla 1.8.9 base mob cap (`EnumCreatureType.getMaxNumberOfCreature`).
    #[inline]
    pub const fn vanilla_cap(self) -> usize {
        match self {
            Self::Hostile => 70,
            Self::Creature => 10,
            Self::Ambient => 15,
            Self::Water => 5,
        }
    }

    /// Exact vanilla 1.8.9 chunk-scaled mob cap: `cap * eligible_chunks / 289` (`SpawnerAnimals.java:58`).
    #[inline]
    pub const fn scaled_cap(self, eligible_chunks: usize) -> usize {
        self.vanilla_cap() * eligible_chunks / MOB_COUNT_DIV
    }

    /// Returns `true` for peaceful categories (`Creature`, `Ambient`, `Water`).
    #[inline]
    pub const fn is_peaceful(self) -> bool {
        !matches!(self, Self::Hostile)
    }
}

/// Supported vanilla 1.8.9 server-side mob archetypes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MobType {
    Zombie,
    Skeleton,
    Creeper,
    Spider,
    Enderman,
    Pig,
    Sheep,
    Cow,
    Chicken,
    Villager,
}

/// Exact vanilla 1.8.9 base attributes and dimensions for a [`MobType`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MobStats {
    pub max_health: f32,
    pub movement_speed: f64,
    pub follow_range: f64,
    pub attack_damage: f32,
    pub width: f32,
    pub height: f32,
    pub eye_height: f32,
}

impl MobType {
    /// Decode a vanilla 1.8.9 `EntityList` numeric mob ID (`S0FPacketSpawnMob`).
    pub const fn from_mob_id(id: u8) -> Option<Self> {
        match id {
            MOB_ID_CREEPER => Some(Self::Creeper),
            MOB_ID_SKELETON => Some(Self::Skeleton),
            MOB_ID_SPIDER => Some(Self::Spider),
            MOB_ID_ZOMBIE => Some(Self::Zombie),
            MOB_ID_ENDERMAN => Some(Self::Enderman),
            MOB_ID_PIG => Some(Self::Pig),
            MOB_ID_SHEEP => Some(Self::Sheep),
            MOB_ID_COW => Some(Self::Cow),
            MOB_ID_CHICKEN => Some(Self::Chicken),
            MOB_ID_VILLAGER => Some(Self::Villager),
            _ => None,
        }
    }

    /// Vanilla 1.8.9 `EntityList` numeric mob ID.
    #[inline]
    pub const fn mob_id(self) -> u8 {
        match self {
            Self::Creeper => MOB_ID_CREEPER,
            Self::Skeleton => MOB_ID_SKELETON,
            Self::Spider => MOB_ID_SPIDER,
            Self::Zombie => MOB_ID_ZOMBIE,
            Self::Enderman => MOB_ID_ENDERMAN,
            Self::Pig => MOB_ID_PIG,
            Self::Sheep => MOB_ID_SHEEP,
            Self::Cow => MOB_ID_COW,
            Self::Chicken => MOB_ID_CHICKEN,
            Self::Villager => MOB_ID_VILLAGER,
        }
    }

    /// Exact vanilla 1.8.9 attributes (`SharedMonsterAttributes` + `setSize` + `getEyeHeight`).
    #[inline]
    pub const fn stats(self) -> MobStats {
        match self {
            Self::Zombie => MobStats {
                max_health: 20.0,
                movement_speed: 0.23,
                follow_range: 35.0,
                attack_damage: 3.0,
                width: 0.6,
                height: 1.95,
                eye_height: 1.74,
            },
            Self::Skeleton => MobStats {
                max_health: 20.0,
                movement_speed: 0.25,
                follow_range: 16.0,
                attack_damage: 2.0,
                width: 0.6,
                height: 1.8,
                eye_height: 1.74,
            },
            Self::Creeper => MobStats {
                max_health: 20.0,
                movement_speed: 0.25,
                follow_range: 16.0,
                attack_damage: 0.0,
                width: 0.6,
                height: 1.8,
                eye_height: 1.53,
            },
            Self::Spider => MobStats {
                max_health: 16.0,
                movement_speed: 0.30,
                follow_range: 16.0,
                attack_damage: 2.0,
                width: 1.4,
                height: 0.9,
                eye_height: 0.65,
            },
            Self::Enderman => MobStats {
                max_health: 40.0,
                movement_speed: 0.30,
                follow_range: 64.0,
                attack_damage: 7.0,
                width: 0.6,
                height: 2.9,
                eye_height: 2.55,
            },
            Self::Pig => MobStats {
                max_health: 10.0,
                movement_speed: 0.25,
                follow_range: 16.0,
                attack_damage: 0.0,
                width: 0.9,
                height: 0.9,
                eye_height: 0.765,
            },
            Self::Sheep => MobStats {
                max_health: 8.0,
                movement_speed: 0.23,
                follow_range: 16.0,
                attack_damage: 0.0,
                width: 0.9,
                height: 1.3,
                eye_height: 1.105,
            },
            Self::Cow => MobStats {
                max_health: 10.0,
                movement_speed: 0.20,
                follow_range: 16.0,
                attack_damage: 0.0,
                width: 0.9,
                height: 1.3,
                eye_height: 1.105,
            },
            Self::Chicken => MobStats {
                max_health: 4.0,
                movement_speed: 0.25,
                follow_range: 16.0,
                attack_damage: 0.0,
                width: 0.4,
                height: 0.7,
                eye_height: 0.7,
            },
            Self::Villager => MobStats {
                max_health: 20.0,
                movement_speed: 0.50,
                follow_range: 16.0,
                attack_damage: 0.0,
                width: 0.6,
                height: 1.8,
                eye_height: 1.62,
            },
        }
    }

    #[inline]
    pub const fn category(self) -> MobCategory {
        match self {
            Self::Zombie | Self::Skeleton | Self::Creeper | Self::Spider | Self::Enderman => {
                MobCategory::Hostile
            }
            Self::Pig | Self::Sheep | Self::Cow | Self::Chicken | Self::Villager => {
                MobCategory::Creature
            }
        }
    }

    /// Passive animals and Villagers never despawn in vanilla 1.8.9 (`EntityAnimal.canDespawn() == false`).
    #[inline]
    pub const fn can_despawn(self) -> bool {
        matches!(self.category(), MobCategory::Hostile)
    }

    /// Returns `true` for undead mobs that burn in bright daylight (`Zombie`, `Skeleton`).
    #[inline]
    pub const fn burns_in_daylight(self) -> bool {
        matches!(self, Self::Zombie | Self::Skeleton)
    }

    /// Returns the vanilla 1.8.9 item IDs that tempt this passive mob.
    #[inline]
    pub const fn tempt_items(self) -> &'static [u16] {
        match self {
            Self::Pig => PIG_TEMPT_ITEMS,
            Self::Sheep | Self::Cow => WHEAT_TEMPT_ITEMS,
            Self::Chicken => CHICKEN_TEMPT_ITEMS,
            _ => NO_TEMPT_ITEMS,
        }
    }

    #[inline]
    pub const fn avoids_water_by_default(self) -> bool {
        matches!(
            self,
            Self::Pig | Self::Sheep | Self::Cow | Self::Villager | Self::Enderman
        )
    }
}

/// Snapshot of a player visible to server-side mob AI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerTarget {
    pub entity_id: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Standing player eye height (`1.62` in vanilla 1.8.9).
    pub eye_height: f32,
    /// Player bounding width (`0.6` in vanilla 1.8.9).
    pub width: f32,
    /// Normalized 3D look direction vector (used for Enderman stare detection).
    pub look_dir: [f64; 3],
    /// Currently held main-hand numeric item ID (used for passive `EntityAITempt`).
    pub held_item_id: Option<u16>,
    /// `true` if wearing a carved pumpkin helmet (blocks Enderman eye-contact aggro).
    pub wearing_pumpkin: bool,
    /// `true` if in Creative or Spectator mode (ignored by hostile targeting).
    pub creative_or_spectator: bool,
    pub alive: bool,
}

impl PlayerTarget {
    /// Construct a standard alive Survival player at `(x, y, z)` looking along `+Z`.
    pub fn new(entity_id: i32, x: f64, y: f64, z: f64) -> Self {
        Self {
            entity_id,
            x,
            y,
            z,
            eye_height: 1.62,
            width: 0.6,
            look_dir: [0.0, 0.0, 1.0],
            held_item_id: None,
            wearing_pumpkin: false,
            creative_or_spectator: false,
            alive: true,
        }
    }

    #[inline]
    pub fn is_targetable_by_hostile(&self) -> bool {
        self.alive && !self.creative_or_spectator
    }
}

/// Server-side world view required by [`ServerMob::tick`] and [`can_spawn_mob_at`].
pub trait MobAiWorld: PathWorld {
    /// `true` during daytime (`worldTime % 24000 < 12000`).
    fn is_daytime(&self) -> bool;

    /// Raw sky light level `0..=15` at `(x, y, z)`.
    fn sky_light_at(&self, x: i32, y: i32, z: i32) -> u8;

    /// Raw block light level `0..=15` at `(x, y, z)`.
    fn block_light_at(&self, x: i32, y: i32, z: i32) -> u8;

    /// Players currently in the dimension.
    fn players(&self) -> &[PlayerTarget];

    /// Effective combined light level `0..=15` at `(x, y, z)`.
    ///
    /// By default subtracts `11` from sky light at night (`World.calculateSkylightSubtracted`),
    /// taking `max(effective_sky, block_light)`.
    fn combined_light_at(&self, x: i32, y: i32, z: i32) -> u8 {
        let sky = self.sky_light_at(x, y, z).min(15);
        let effective_sky = if self.is_daytime() {
            sky
        } else {
            sky.saturating_sub(11)
        };
        effective_sky.max(self.block_light_at(x, y, z).min(15))
    }

    /// Vanilla `Entity.getBrightness(1.0F)` lookup (`0.0..=1.0`).
    fn brightness_at(&self, x: i32, y: i32, z: i32) -> f32 {
        let lvl = self.combined_light_at(x, y, z).min(15) as usize;
        VANILLA_LIGHT_BRIGHTNESS_TABLE[lvl]
    }

    /// Returns `true` if block `(x, y, z)` is `Blocks.grass` (required under passive animal spawns).
    fn is_grass_at(&self, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }

    /// Returns `true` if block `(x, y, z)` is `Blocks.bedrock` or `Blocks.barrier` (forbids spawns).
    fn is_bedrock_or_barrier_at(&self, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }

    /// Returns `true` when world difficulty is Peaceful (`EnumDifficulty.PEACEFUL`).
    fn is_peaceful(&self) -> bool {
        false
    }

    /// Vanilla 1.8.9 `EnumDifficulty.getDifficultyId()` (`0` = Peaceful, `1` = Easy, `2` = Normal, `3` = Hard).
    fn difficulty_id(&self) -> u8 {
        if self.is_peaceful() { 0 } else { 2 }
    }

    /// Line-of-sight ray check between eye positions (`EntitySenses.canSee`).
    fn can_see(&self, from: [f64; 3], to: [f64; 3]) -> bool {
        let dx = to[0] - from[0];
        let dy = to[1] - from[1];
        let dz = to[2] - from[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist < 1e-6 {
            return true;
        }
        let steps = (dist * 4.0).ceil().max(1.0) as i32;
        for step in 1..steps {
            let t = step as f64 / steps as f64;
            let px = (from[0] + dx * t).floor() as i32;
            let py = (from[1] + dy * t).floor() as i32;
            let pz = (from[2] + dz * t).floor() as i32;
            if self.path_block_at(px, py, pz) == PathBlockKind::Solid {
                return false;
            }
        }
        true
    }
}

/// Events emitted by [`ServerMob::tick`] and [`ServerMob::apply_damage`] for the server loop.
#[derive(Debug, Clone, PartialEq)]
pub enum MobTickEvent {
    /// Melee hit landed (`EntityAIAttackOnCollide` / `EntityMob.attackEntityAsMob`).
    MeleeAttack {
        attacker_id: i32,
        target_id: i32,
        damage: f32,
    },
    /// Skeleton arrow released (`EntityAIArrowAttack` / `EntitySkeleton.attackEntityWithRangedAttack`).
    ShootArrow {
        shooter_id: i32,
        target_id: i32,
        velocity_scale: f32,
        damage: f32,
    },
    /// Creeper fuse started hissing (`creeper.primed`).
    CreeperPrimed { mob_id: i32 },
    /// Creeper detonated at `time_since_ignited >= 30` (`EntityCreeper.explode`).
    Explode {
        mob_id: i32,
        x: f64,
        y: f64,
        z: f64,
        radius: f32,
        powered: bool,
    },
    /// Spider leaped toward target (`EntityAILeapAtTarget`, `vy = 0.4`).
    Leap {
        mob_id: i32,
        vx: f64,
        vy: f64,
        vz: f64,
    },
    /// Enderman locked onto player after eye contact (`mob.endermen.stare`).
    EndermanStareAggro { mob_id: i32, target_id: i32 },
    /// Enderman safely teleported (`mob.endermen.portal`).
    Teleport {
        mob_id: i32,
        from: [f64; 3],
        to: [f64; 3],
    },
    /// Undead mob ignited by daylight (`setFire(8)` -> `160` ticks).
    SetOnFire { mob_id: i32, fire_ticks: u32 },
    /// Periodic fire burn damage (`1.0` every 20 ticks).
    FireDamage { mob_id: i32, damage: f32 },
    /// Enderman water contact damage (`1.0` per tick in water).
    WaterDamage { mob_id: i32, damage: f32 },
    /// Mob despawned (e.g. `> 128` blocks from all players or Peaceful mode).
    Despawned { mob_id: i32 },
    /// Mob reached `health <= 0.0`.
    Died { mob_id: i32 },
}

/// Complete server-side Minecraft 1.8.9 mob agent with AI tasks, pathfinding, and physics step.
#[derive(Debug, Clone)]
pub struct ServerMob {
    pub entity_id: i32,
    pub mob_type: MobType,
    pub stats: MobStats,
    pub alive: bool,
    pub persistent: bool,
    pub is_baby: bool,

    // Spatial state
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub on_ground: bool,
    pub in_water: bool,
    pub in_lava: bool,
    pub collided_horizontally: bool,

    // Health, burning, combat & panic state
    pub health: f32,
    pub fire_ticks: u32,
    pub has_helmet: bool,
    pub hurt_ticks: u8,
    pub idle_ticks: u32,
    /// Remaining ticks of passive panic / revenge window (`100` ticks when hit, `EntityLivingBase`).
    pub revenge_ticks: u32,
    pub revenge_target: Option<i32>,
    pub attack_target: Option<i32>,

    // Creeper fuse state (EntityCreeper)
    /// `-1` = idle/defusing, `+1` = swelling.
    pub creeper_state: i8,
    pub time_since_ignited: i32,
    pub last_active_time: i32,
    pub fuse_time: i32,
    pub explosion_radius: f32,
    pub powered: bool,
    pub ignited: bool,

    // Skeleton bow state (EntityAIArrowAttack)
    pub arrow_cooldown: i32,
    pub arrow_see_ticks: u32,
    pub strafe_clockwise: bool,
    pub strafe_ticks: u32,

    // Melee state (EntityAIAttackOnCollide)
    pub melee_attack_cooldown: u32,
    pub repath_delay: u32,
    pub last_target_pos: [f64; 3],

    // Enderman state (EntityEnderman)
    pub screaming: bool,
    pub aggressive: bool,
    pub stare_ticks: u32,

    // Tempt, WatchClosest & LookIdle state
    pub tempt_target: Option<i32>,
    pub tempt_delay: u32,
    pub watch_target: Option<i32>,
    pub watch_ticks: u32,
    pub look_idle_ticks: u32,
    pub look_idle_dir: [f64; 2],

    // Navigation & AI task scheduler
    pub active_speed_mult: f64,
    pub current_path: Option<Path>,
    pub tasks: EntityAiTasks,
    pub rng_state: u64,
}

impl ServerMob {
    /// Spawn a server-side mob with exact vanilla 1.8.9 attributes and AI task table.
    pub fn new(entity_id: i32, mob_type: MobType, x: f64, y: f64, z: f64) -> Self {
        let stats = mob_type.stats();
        let tasks = Self::build_default_tasks(mob_type);
        let seed = ((entity_id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
            ^ ((mob_type.mob_id() as u64) << 32)
            ^ 0xD1B5_4A32_D192_ED03;

        Self {
            entity_id,
            mob_type,
            stats,
            alive: true,
            persistent: false,
            is_baby: false,
            x,
            y,
            z,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            on_ground: true,
            in_water: false,
            in_lava: false,
            collided_horizontally: false,
            health: stats.max_health,
            fire_ticks: 0,
            has_helmet: false,
            hurt_ticks: 0,
            idle_ticks: 0,
            revenge_ticks: 0,
            revenge_target: None,
            attack_target: None,
            creeper_state: -1,
            time_since_ignited: 0,
            last_active_time: 0,
            fuse_time: 30,
            explosion_radius: 3.0,
            powered: false,
            ignited: false,
            arrow_cooldown: -1,
            arrow_see_ticks: 0,
            strafe_clockwise: false,
            strafe_ticks: 0,
            melee_attack_cooldown: 0,
            repath_delay: 0,
            last_target_pos: [0.0; 3],
            screaming: false,
            aggressive: false,
            stare_ticks: 0,
            tempt_target: None,
            tempt_delay: 0,
            watch_target: None,
            watch_ticks: 0,
            look_idle_ticks: 0,
            look_idle_dir: [0.0, 1.0],
            active_speed_mult: 1.0,
            current_path: None,
            tasks,
            rng_state: if seed == 0 { 1 } else { seed },
        }
    }

    /// Override the deterministic PRNG seed (useful for reproducible simulations/tests).
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.rng_state = if seed == 0 { 1 } else { seed };
        self
    }

    /// Build the exact vanilla 1.8.9 `EntityAITasks` list for `mob_type`.
    pub fn build_default_tasks(mob_type: MobType) -> EntityAiTasks {
        let mut tasks = EntityAiTasks::new();
        match mob_type {
            MobType::Zombie => {
                tasks.add_task(0, AiGoalKind::Swim);
                tasks.add_task(
                    2,
                    AiGoalKind::AttackOnCollide {
                        speed_mult: 1.0,
                        long_memory: false,
                    },
                );
                tasks.add_task(
                    7,
                    AiGoalKind::Wander {
                        speed_mult: 1.0,
                        execution_chance: 120,
                    },
                );
                tasks.add_task(
                    8,
                    AiGoalKind::WatchClosest {
                        max_distance: 8.0,
                        chance: 0.02,
                    },
                );
                tasks.add_task(8, AiGoalKind::LookIdle);
            }
            MobType::Skeleton => {
                tasks.add_task(1, AiGoalKind::Swim);
                tasks.add_task(
                    4,
                    AiGoalKind::ArrowAttack {
                        speed_mult: 1.0,
                        min_cooldown: 20,
                        max_cooldown: 60,
                        max_range: 15.0,
                    },
                );
                tasks.add_task(
                    5,
                    AiGoalKind::Wander {
                        speed_mult: 1.0,
                        execution_chance: 120,
                    },
                );
                tasks.add_task(
                    6,
                    AiGoalKind::WatchClosest {
                        max_distance: 8.0,
                        chance: 0.02,
                    },
                );
                tasks.add_task(6, AiGoalKind::LookIdle);
            }
            MobType::Creeper => {
                tasks.add_task(1, AiGoalKind::Swim);
                tasks.add_task(2, AiGoalKind::CreeperSwell);
                tasks.add_task(
                    4,
                    AiGoalKind::AttackOnCollide {
                        speed_mult: 1.0,
                        long_memory: false,
                    },
                );
                tasks.add_task(
                    5,
                    AiGoalKind::Wander {
                        speed_mult: 0.8,
                        execution_chance: 120,
                    },
                );
                tasks.add_task(
                    6,
                    AiGoalKind::WatchClosest {
                        max_distance: 8.0,
                        chance: 0.02,
                    },
                );
                tasks.add_task(6, AiGoalKind::LookIdle);
            }
            MobType::Spider => {
                tasks.add_task(1, AiGoalKind::Swim);
                tasks.add_task(3, AiGoalKind::LeapAtTarget { leap_motion_y: 0.4 });
                tasks.add_task(
                    4,
                    AiGoalKind::AttackOnCollide {
                        speed_mult: 1.0,
                        long_memory: true,
                    },
                );
                tasks.add_task(
                    5,
                    AiGoalKind::Wander {
                        speed_mult: 0.8,
                        execution_chance: 120,
                    },
                );
                tasks.add_task(
                    6,
                    AiGoalKind::WatchClosest {
                        max_distance: 8.0,
                        chance: 0.02,
                    },
                );
                tasks.add_task(6, AiGoalKind::LookIdle);
            }
            MobType::Enderman => {
                tasks.add_task(0, AiGoalKind::Swim);
                tasks.add_task(1, AiGoalKind::EndermanStare);
                tasks.add_task(
                    2,
                    AiGoalKind::AttackOnCollide {
                        speed_mult: 1.0,
                        long_memory: false,
                    },
                );
                tasks.add_task(
                    7,
                    AiGoalKind::Wander {
                        speed_mult: 1.0,
                        execution_chance: 120,
                    },
                );
                tasks.add_task(
                    8,
                    AiGoalKind::WatchClosest {
                        max_distance: 8.0,
                        chance: 0.02,
                    },
                );
                tasks.add_task(8, AiGoalKind::LookIdle);
            }
            MobType::Pig | MobType::Sheep | MobType::Cow | MobType::Chicken => {
                let tempt_speed = match mob_type {
                    MobType::Pig => 1.2,
                    MobType::Sheep => 1.1,
                    MobType::Cow => 1.25,
                    MobType::Chicken => 1.0,
                    _ => 1.0,
                };
                tasks.add_task(0, AiGoalKind::Swim);
                tasks.add_task(1, AiGoalKind::Panic { speed_mult: 1.25 });
                tasks.add_task(
                    3,
                    AiGoalKind::Tempt {
                        speed_mult: tempt_speed,
                        tempt_items: mob_type.tempt_items(),
                        scared_by_movement: false,
                    },
                );
                tasks.add_task(
                    5,
                    AiGoalKind::Wander {
                        speed_mult: 1.0,
                        execution_chance: 120,
                    },
                );
                tasks.add_task(
                    6,
                    AiGoalKind::WatchClosest {
                        max_distance: 6.0,
                        chance: 0.02,
                    },
                );
                tasks.add_task(7, AiGoalKind::LookIdle);
            }
            MobType::Villager => {
                tasks.add_task(0, AiGoalKind::Swim);
                tasks.add_task(
                    9,
                    AiGoalKind::Wander {
                        speed_mult: 0.6,
                        execution_chance: 120,
                    },
                );
                tasks.add_task(
                    10,
                    AiGoalKind::WatchClosest {
                        max_distance: 8.0,
                        chance: 0.02,
                    },
                );
                tasks.add_task(10, AiGoalKind::LookIdle);
            }
        }
        tasks
    }

    /// World-space eye position `[x, y + eye_height, z]`.
    #[inline]
    pub fn eye_pos(&self) -> [f64; 3] {
        [self.x, self.y + self.stats.eye_height as f64, self.z]
    }

    /// Squared distance from this mob's feet to `(tx, ty, tz)`.
    #[inline]
    pub fn distance_sq_to(&self, tx: f64, ty: f64, tz: f64) -> f64 {
        let dx = tx - self.x;
        let dy = ty - self.y;
        let dz = tz - self.z;
        dx * dx + dy * dy + dz * dz
    }

    /// Effective movement speed in blocks/tick (includes Enderman aggro `+0.15` speed boost).
    #[inline]
    pub fn effective_movement_speed(&self) -> f64 {
        let base = if self.mob_type == MobType::Enderman && self.screaming {
            self.stats.movement_speed + 0.15
        } else {
            self.stats.movement_speed
        };
        base * self.active_speed_mult
    }

    /// Exact vanilla 1.8.9 `Entity.getMaxFallHeight()` (Creeper jumps off higher cliffs when chasing).
    #[inline]
    pub fn max_fall_height(&self) -> i32 {
        if self.mob_type == MobType::Creeper && self.attack_target.is_some() {
            3 + (self.health - 1.0).max(0.0) as i32
        } else {
            3
        }
    }

    /// Returns `true` if this passive mob is currently panicking (`revenge_ticks > 0` or `fire_ticks > 0`).
    #[inline]
    pub fn is_panicking(&self) -> bool {
        self.tasks
            .has_active_goal(|g| matches!(g, AiGoalKind::Panic { .. }))
    }

    /// Exact vanilla 1.8.9 `EntityCreeper.getCreeperFlashIntensity(partialTicks)`.
    #[inline]
    pub fn creeper_flash_intensity(&self, partial_ticks: f32) -> f32 {
        let denom = (self.fuse_time - 2).max(1) as f32;
        (self.last_active_time as f32
            + (self.time_since_ignited - self.last_active_time) as f32 * partial_ticks)
            / denom
    }

    /// Exact vanilla 1.8.9 undead daylight-burning condition:
    /// `Zombie`/`Skeleton`, daytime, `sky_light > 12`, `!in_water`, `!has_helmet`, `!is_baby`.
    pub fn should_burn_in_daylight(&self, world: &dyn MobAiWorld) -> bool {
        if !self.mob_type.burns_in_daylight() || self.is_baby || self.in_water || self.has_helmet {
            return false;
        }
        if !world.is_daytime() {
            return false;
        }
        let bx = self.x.floor() as i32;
        let by = self.y.round() as i32;
        let bz = self.z.floor() as i32;
        world.sky_light_at(bx, by, bz) > 12
    }

    /// Exact vanilla 1.8.9 `EntityEnderman.shouldAttackPlayer(EntityPlayer)`.
    ///
    /// Returns `true` if the player is alive, not creative/spectator, not wearing a pumpkin,
    /// within `64.0` blocks, has line-of-sight, and `dot(look_dir, to_enderman_norm) > 1.0 - 0.025 / dist`.
    pub fn is_player_staring(&self, player: &PlayerTarget, world: &dyn MobAiWorld) -> bool {
        if !player.is_targetable_by_hostile() || player.wearing_pumpkin {
            return false;
        }
        let to_x = self.x - player.x;
        let to_y = (self.y + (self.stats.height as f64) * 0.5)
            - (player.y + player.eye_height as f64);
        let to_z = self.z - player.z;
        let dist = (to_x * to_x + to_y * to_y + to_z * to_z).sqrt();
        if dist < 1e-4 || dist > self.stats.follow_range {
            return false;
        }

        let look_len = (player.look_dir[0] * player.look_dir[0]
            + player.look_dir[1] * player.look_dir[1]
            + player.look_dir[2] * player.look_dir[2])
            .sqrt();
        if look_len < 1e-6 {
            return false;
        }
        let lx = player.look_dir[0] / look_len;
        let ly = player.look_dir[1] / look_len;
        let lz = player.look_dir[2] / look_len;

        let dot = (lx * to_x + ly * to_y + lz * to_z) / dist;
        if dot <= 1.0 - 0.025 / dist {
            return false;
        }

        let player_eye = [player.x, player.y + player.eye_height as f64, player.z];
        world.can_see(player_eye, self.eye_pos())
    }

    /// Exact vanilla 1.8.9 `EntityEnderman.teleportRandomly()` / `teleportTo()`:
    /// searches random offsets within `+-32` blocks, drops down to solid ground, and verifies
    /// full non-solid, non-liquid, non-hazard body clearance before moving.
    pub fn try_teleport_randomly(&mut self, world: &dyn MobAiWorld) -> Option<([f64; 3], [f64; 3])> {
        let old_pos = [self.x, self.y, self.z];
        let body_h = self.stats.height.ceil().max(1.0) as i32;

        for _ in 0..64 {
            let tx = self.x + (next_f64(&mut self.rng_state) - 0.5) * 64.0;
            let ty = self.y + (next_int(&mut self.rng_state, 64) as i32 - 32) as f64;
            let tz = self.z + (next_f64(&mut self.rng_state) - 0.5) * 64.0;

            let bx = tx.floor() as i32;
            let mut by = ty.floor() as i32;
            let bz = tz.floor() as i32;

            // Drop down until standing on a solid block (`EntityEnderman.teleportTo` lines 204-213).
            let mut found_ground = false;
            let mut drop_steps = 0;
            while by > 0 && drop_steps < 64 {
                if world.path_block_at(bx, by - 1, bz).blocks_movement() {
                    found_ground = true;
                    break;
                }
                by -= 1;
                drop_steps += 1;
            }
            if !found_ground {
                continue;
            }

            // Ensure no solid, liquid, or hazard intersects the Enderman's vertical clearance.
            let mut clear = true;
            for dy in 0..body_h {
                match world.path_block_at(bx, by + dy, bz) {
                    PathBlockKind::Air => {}
                    _ => {
                        clear = false;
                        break;
                    }
                }
            }
            if !clear {
                continue;
            }

            let new_pos = [tx, by as f64, tz];
            self.x = new_pos[0];
            self.y = new_pos[1];
            self.z = new_pos[2];
            self.vx = 0.0;
            self.vy = 0.0;
            self.vz = 0.0;
            self.on_ground = true;
            self.in_water = false;
            self.current_path = None;
            return Some((old_pos, new_pos));
        }

        None
    }

    /// Apply incoming damage to this mob (triggers passive 100-tick panic, hostile retaliation,
    /// and Enderman projectile dodge / teleport).
    pub fn apply_damage(
        &mut self,
        amount: f32,
        attacker_id: Option<i32>,
        indirect_projectile: bool,
        world: &dyn MobAiWorld,
    ) -> Vec<MobTickEvent> {
        let mut events = Vec::new();
        if !self.alive || amount <= 0.0 {
            return events;
        }

        // Enderman dodges projectiles by teleporting away (`EntityEnderman.attackEntityFrom` line 306).
        if self.mob_type == MobType::Enderman {
            self.screaming = true;
            if indirect_projectile {
                self.aggressive = false;
                if let Some((from, to)) = self.try_teleport_randomly(world) {
                    events.push(MobTickEvent::Teleport {
                        mob_id: self.entity_id,
                        from,
                        to,
                    });
                    return events;
                }
            } else if attacker_id.is_some() {
                self.aggressive = true;
            }
        }

        self.health = (self.health - amount).max(0.0);
        self.hurt_ticks = 10;
        self.revenge_ticks = 100;
        self.revenge_target = attacker_id;

        if let Some(aid) = attacker_id {
            if self.mob_type.category() == MobCategory::Hostile {
                self.attack_target = Some(aid);
            }
        }

        if self.health <= 0.0 {
            self.alive = false;
            self.current_path = None;
            events.push(MobTickEvent::Died {
                mob_id: self.entity_id,
            });
            return events;
        }

        // Enderman also attempts random teleport when damaged (e.g. non-melee / unblockable or wet).
        if self.mob_type == MobType::Enderman && attacker_id.is_none() {
            if let Some((from, to)) = self.try_teleport_randomly(world) {
                events.push(MobTickEvent::Teleport {
                    mob_id: self.entity_id,
                    from,
                    to,
                });
            }
        }

        events
    }

    /// Build a [`PathFinder`] tuned to this mob's dimensions, fall height, and water preference.
    pub fn pathfinder(&self) -> PathFinder {
        PathFinder::new(PathFinderConfig {
            entity_width: self.stats.width,
            entity_height: self.stats.height,
            max_fall_height: self.max_fall_height(),
            max_distance: self.stats.follow_range.max(16.0) as f32,
            max_nodes: 512,
            can_swim: true,
            avoids_water: self.mob_type.avoids_water_by_default(),
            can_enter_doors: self.mob_type == MobType::Villager,
            can_break_doors: self.mob_type == MobType::Zombie,
            min_y: 0,
        })
    }

    /// Advance this mob by one 20 Hz server tick (`EntityLiving.onUpdate` + `updateEntityActionState`).
    pub fn tick(&mut self, world: &dyn MobAiWorld) -> Vec<MobTickEvent> {
        let mut events = Vec::new();
        if !self.alive {
            return events;
        }

        // 1. Peaceful mode instant removal for hostiles (`EntityMob.onUpdate` line 35).
        if world.is_peaceful() && self.mob_type.category() == MobCategory::Hostile {
            self.alive = false;
            events.push(MobTickEvent::Despawned {
                mob_id: self.entity_id,
            });
            return events;
        }

        // 2. Despawn check (`EntityLiving.despawnEntity`).
        self.idle_ticks = self.idle_ticks.saturating_add(1);
        let default_cfg = SpawnerConfig::default();
        let despawn = evaluate_despawn(
            self.mob_type,
            self.persistent,
            [self.x, self.y, self.z],
            self.idle_ticks,
            world.players(),
            &default_cfg,
            || next_u32(&mut self.rng_state),
        );
        match despawn {
            DespawnDecision::InstantDespawn | DespawnDecision::RandomDespawn => {
                self.alive = false;
                events.push(MobTickEvent::Despawned {
                    mob_id: self.entity_id,
                });
                return events;
            }
            DespawnDecision::Keep => {
                // Reset idle age if any player is within 32 blocks (`var8 < 1024.0`).
                if world
                    .players()
                    .iter()
                    .any(|p| self.distance_sq_to(p.x, p.y, p.z) < 1024.0)
                {
                    self.idle_ticks = 0;
                }
            }
        }

        // 3. Sense fluid state at feet.
        let feet_block = world.path_block_at(
            self.x.floor() as i32,
            self.y.floor() as i32,
            self.z.floor() as i32,
        );
        self.in_water = feet_block == PathBlockKind::Water;
        self.in_lava = feet_block == PathBlockKind::Hazard;
        if self.in_water && self.fire_ticks > 0 {
            self.fire_ticks = 0;
        }

        // 4. Timers (hurt, revenge 100-tick panic window, tempt delay).
        if self.hurt_ticks > 0 {
            self.hurt_ticks -= 1;
        }
        if self.revenge_ticks > 0 {
            self.revenge_ticks -= 1;
            if self.revenge_ticks == 0 {
                self.revenge_target = None;
            }
        }
        if self.tempt_delay > 0 {
            self.tempt_delay -= 1;
        }

        // 5. Undead daylight burning (`EntityZombie.onLivingUpdate` / `EntitySkeleton.onLivingUpdate`).
        if self.should_burn_in_daylight(world) {
            let bx = self.x.floor() as i32;
            let by = self.y.round() as i32;
            let bz = self.z.floor() as i32;
            let sky = world.sky_light_at(bx, by, bz).min(15) as usize;
            let brightness = VANILLA_LIGHT_BRIGHTNESS_TABLE[sky];
            if brightness > 0.5 && next_f32(&mut self.rng_state) * 30.0 < (brightness - 0.4) * 2.0 {
                if self.fire_ticks < 160 {
                    self.fire_ticks = 160;
                    events.push(MobTickEvent::SetOnFire {
                        mob_id: self.entity_id,
                        fire_ticks: 160,
                    });
                }
            }
        }

        // Fire burn tick (`1.0` damage every 20 ticks).
        if self.fire_ticks > 0 {
            self.fire_ticks -= 1;
            if self.fire_ticks % 20 == 0 {
                self.health = (self.health - 1.0).max(0.0);
                events.push(MobTickEvent::FireDamage {
                    mob_id: self.entity_id,
                    damage: 1.0,
                });
                if self.health <= 0.0 {
                    self.alive = false;
                    events.push(MobTickEvent::Died {
                        mob_id: self.entity_id,
                    });
                    return events;
                }
            }
        }

        // 6. Enderman wetness damage & teleport (`EntityEnderman.updateAITasks` line 152).
        if self.mob_type == MobType::Enderman && self.in_water {
            self.health = (self.health - 1.0).max(0.0);
            events.push(MobTickEvent::WaterDamage {
                mob_id: self.entity_id,
                damage: 1.0,
            });
            if self.health <= 0.0 {
                self.alive = false;
                events.push(MobTickEvent::Died {
                    mob_id: self.entity_id,
                });
                return events;
            }
            if let Some((from, to)) = self.try_teleport_randomly(world) {
                events.push(MobTickEvent::Teleport {
                    mob_id: self.entity_id,
                    from,
                    to,
                });
            }
        }

        // 7. Target acquisition (`targetTasks`).
        self.update_target_selector(world, &mut events);

        // 8. AI goal selector (`tasks.onUpdateTasks()`).
        let mut tasks = std::mem::take(&mut self.tasks);
        {
            let mut runner = MobTaskRunner {
                mob: self,
                world,
                events: &mut events,
            };
            tasks.on_update_tasks(&mut runner);
        }
        self.tasks = tasks;

        // 9. Creeper exact 30-tick fuse state machine (`EntityCreeper.onUpdate` lines 102-123).
        if self.mob_type == MobType::Creeper && self.alive {
            self.last_active_time = self.time_since_ignited;
            if self.ignited {
                self.creeper_state = 1;
            }
            if self.creeper_state > 0 && self.time_since_ignited == 0 {
                events.push(MobTickEvent::CreeperPrimed {
                    mob_id: self.entity_id,
                });
            }
            self.time_since_ignited = (self.time_since_ignited + self.creeper_state as i32).max(0);
            if self.time_since_ignited >= self.fuse_time {
                self.time_since_ignited = self.fuse_time;
                self.alive = false;
                let mult = if self.powered { 2.0 } else { 1.0 };
                events.push(MobTickEvent::Explode {
                    mob_id: self.entity_id,
                    x: self.x,
                    y: self.y,
                    z: self.z,
                    radius: self.explosion_radius * mult,
                    powered: self.powered,
                });
                return events;
            }
        }

        // 10. Navigation waypoint following + physics integration.
        self.step_navigation_and_physics(world);

        events
    }

    fn update_target_selector(&mut self, world: &dyn MobAiWorld, events: &mut Vec<MobTickEvent>) {
        // Validate existing target.
        if let Some(tid) = self.attack_target {
            let still_valid = world.players().iter().find(|p| p.entity_id == tid).is_some_and(|p| {
                p.is_targetable_by_hostile()
                    && self.distance_sq_to(p.x, p.y, p.z)
                        <= self.stats.follow_range * self.stats.follow_range
            });
            if !still_valid {
                self.attack_target = None;
                if self.mob_type == MobType::Enderman {
                    self.screaming = false;
                    self.aggressive = false;
                }
            }
        }

        match self.mob_type {
            MobType::Zombie | MobType::Skeleton | MobType::Creeper => {
                if self.attack_target.is_none() {
                    if let Some(p) = self.find_nearest_hostile_target(world, self.stats.follow_range)
                    {
                        self.attack_target = Some(p.entity_id);
                    }
                }
            }
            MobType::Spider => {
                let brightness = world.brightness_at(
                    self.x.floor() as i32,
                    self.y.floor() as i32,
                    self.z.floor() as i32,
                );
                // Vanilla EntitySpider: neutral in bright daylight (brightness >= 0.5).
                if self.attack_target.is_none() && brightness < 0.5 {
                    if let Some(p) = self.find_nearest_hostile_target(world, self.stats.follow_range)
                    {
                        self.attack_target = Some(p.entity_id);
                    }
                } else if self.attack_target.is_some()
                    && brightness >= 0.5
                    && self.revenge_ticks == 0
                    && next_int(&mut self.rng_state, 100) == 0
                {
                    self.attack_target = None;
                }
            }
            MobType::Enderman => {
                if self.attack_target.is_none() {
                    for p in world.players() {
                        if self.is_player_staring(p, world) {
                            self.attack_target = Some(p.entity_id);
                            self.screaming = true;
                            self.aggressive = true;
                            self.stare_ticks = 5;
                            events.push(MobTickEvent::EndermanStareAggro {
                                mob_id: self.entity_id,
                                target_id: p.entity_id,
                            });
                            break;
                        }
                    }
                }
            }
            MobType::Pig | MobType::Sheep | MobType::Cow | MobType::Chicken | MobType::Villager => {
                // Passive / neutral mobs do not acquire hostile attack targets.
            }
        }
    }

    fn find_nearest_hostile_target<'a>(
        &self,
        world: &'a dyn MobAiWorld,
        max_range: f64,
    ) -> Option<&'a PlayerTarget> {
        let max_sq = max_range * max_range;
        let mut best: Option<(&PlayerTarget, f64)> = None;
        for p in world.players() {
            if !p.is_targetable_by_hostile() {
                continue;
            }
            let d2 = self.distance_sq_to(p.x, p.y, p.z);
            if d2 <= max_sq {
                if best.is_none_or(|(_, bd2)| d2 < bd2) {
                    best = Some((p, d2));
                }
            }
        }
        best.map(|(p, _)| p)
    }

    fn find_nearest_player<'a>(
        &self,
        world: &'a dyn MobAiWorld,
        max_range: f64,
    ) -> Option<&'a PlayerTarget> {
        let max_sq = max_range * max_range;
        let mut best: Option<(&PlayerTarget, f64)> = None;
        for p in world.players() {
            if !p.alive {
                continue;
            }
            let d2 = self.distance_sq_to(p.x, p.y, p.z);
            if d2 <= max_sq {
                if best.is_none_or(|(_, bd2)| d2 < bd2) {
                    best = Some((p, d2));
                }
            }
        }
        best.map(|(p, _)| p)
    }

    fn face_point(&mut self, tx: f64, ty: f64, tz: f64, max_yaw_step: f32, max_pitch_step: f32) {
        let dx = tx - self.x;
        let dy = ty - (self.y + self.stats.eye_height as f64);
        let dz = tz - self.z;
        let horiz = (dx * dx + dz * dz).sqrt();
        if horiz > 1e-6 {
            let target_yaw = (dz.atan2(dx).to_degrees() as f32) - 90.0;
            self.yaw = update_rotation(self.yaw, target_yaw, max_yaw_step);
            self.head_yaw = self.yaw;
        }
        let target_pitch = -(dy.atan2(horiz).to_degrees() as f32);
        self.pitch = update_rotation(self.pitch, target_pitch, max_pitch_step);
    }

    fn pick_random_walkable_target(
        &mut self,
        world: &dyn MobAiWorld,
        xz_range: i32,
        y_range: i32,
    ) -> Option<[i32; 3]> {
        let origin_x = self.x.floor() as i32;
        let origin_y = self.y.floor() as i32;
        let origin_z = self.z.floor() as i32;
        let span_xz = (xz_range * 2 + 1).max(1) as u32;
        let span_y = (y_range * 2 + 1).max(1) as u32;

        for _ in 0..10 {
            let rx = origin_x + next_int(&mut self.rng_state, span_xz) as i32 - xz_range;
            let ry = origin_y + next_int(&mut self.rng_state, span_y) as i32 - y_range;
            let rz = origin_z + next_int(&mut self.rng_state, span_xz) as i32 - xz_range;

            if rx == origin_x && rz == origin_z {
                continue;
            }
            if ry <= 0 {
                continue;
            }

            let feet = world.path_block_at(rx, ry, rz);
            let head = world.path_block_at(rx, ry + 1, rz);
            let below = world.path_block_at(rx, ry - 1, rz);
            if feet == PathBlockKind::Air && head == PathBlockKind::Air && below.is_solid_support() {
                return Some([rx, ry, rz]);
            }
        }
        None
    }

    fn try_path_to(&mut self, world: &dyn MobAiWorld, goal: [f64; 3], speed_mult: f64) -> bool {
        let pf = self.pathfinder();
        if let Some(path) =
            pf.find_path_coords(world, [self.x, self.y, self.z], goal, self.in_water, self.in_lava)
        {
            self.active_speed_mult = speed_mult;
            let mut p = path;
            // Skip start node (index 0) because the mob is already inside that cell.
            if p.nodes.len() > 1 {
                p.advance();
            }
            self.current_path = Some(p);
            true
        } else {
            false
        }
    }

    fn step_navigation_and_physics(&mut self, world: &dyn MobAiWorld) {
        // Advance along active path if any.
        let mut desired_vx = 0.0;
        let mut desired_vz = 0.0;
        let mut has_nav = false;
        // Exact vanilla PathEntity.getVectorFromIndex: xCoord + floor(width + 1.0) * 0.5.
        let node_center_offset = ((self.stats.width + 1.0).floor().max(1.0) as f64) * 0.5;

        if let Some(path) = self.current_path.as_mut() {
            while let Some(node) = path.current_node() {
                let cx = node.x as f64 + node_center_offset;
                let cy = node.y as f64;
                let cz = node.z as f64 + node_center_offset;
                let dx = cx - self.x;
                let dz = cz - self.z;
                let dy = cy - self.y;
                let reach = (self.stats.width as f64 * 0.5).max(0.35);
                if dx * dx + dz * dz <= reach * reach && dy.abs() <= 1.0 {
                    path.advance();
                } else {
                    break;
                }
            }

            if let Some(node) = path.current_node() {
                let cx = node.x as f64 + node_center_offset;
                let cy = node.y as f64;
                let cz = node.z as f64 + node_center_offset;
                let dx = cx - self.x;
                let dz = cz - self.z;
                let dy = cy - self.y;
                let horiz = (dx * dx + dz * dz).sqrt();
                let speed = self.effective_movement_speed();
                if horiz > 1e-6 {
                    let step = speed.min(horiz);
                    desired_vx = (dx / horiz) * step;
                    desired_vz = (dz / horiz) * step;
                    let target_yaw = (dz.atan2(dx).to_degrees() as f32) - 90.0;
                    self.yaw = update_rotation(self.yaw, target_yaw, 30.0);
                    self.head_yaw = self.yaw;
                    has_nav = true;
                }
                if dy > 0.5 && self.on_ground {
                    self.vy = VANILLA_JUMP_VELOCITY;
                    self.on_ground = false;
                }
            } else {
                self.current_path = None;
            }
        }

        if has_nav {
            if self.on_ground {
                self.vx = desired_vx;
                self.vz = desired_vz;
            } else {
                // Blend horizontal steering in mid-air so leaps preserve momentum.
                self.vx = self.vx * 0.7 + desired_vx * 0.3;
                self.vz = self.vz * 0.7 + desired_vz * 0.3;
            }
        } else if self.on_ground {
            self.vx *= 0.6;
            self.vz *= 0.6;
            if self.vx.abs() < 1e-4 {
                self.vx = 0.0;
            }
            if self.vz.abs() < 1e-4 {
                self.vz = 0.0;
            }
        }

        // Apply horizontal motion with solid-block collision check.
        self.collided_horizontally = false;
        let next_x = self.x + self.vx;
        let feet_y = self.y.floor() as i32;
        if !world
            .path_block_at(next_x.floor() as i32, feet_y, self.z.floor() as i32)
            .blocks_movement()
        {
            self.x = next_x;
        } else {
            self.vx = 0.0;
            self.collided_horizontally = true;
        }

        let next_z = self.z + self.vz;
        if !world
            .path_block_at(self.x.floor() as i32, feet_y, next_z.floor() as i32)
            .blocks_movement()
        {
            self.z = next_z;
        } else {
            self.vz = 0.0;
            self.collided_horizontally = true;
        }

        // Spider wall climbing (`EntitySpider.isOnLadder` when horizontally against a solid block).
        if self.mob_type == MobType::Spider && self.collided_horizontally {
            self.vy = 0.2;
            self.on_ground = false;
        }

        // Chicken slow-falling (`EntityChicken.onLivingUpdate` line 71).
        if self.mob_type == MobType::Chicken && !self.on_ground && self.vy < 0.0 {
            self.vy *= 0.6;
        }

        // Vertical motion & gravity.
        let next_y = self.y + self.vy;
        let cx = self.x.floor() as i32;
        let cz = self.z.floor() as i32;
        let below_y = (next_y - 1e-4).floor() as i32;

        if self.vy <= 0.0 && world.path_block_at(cx, below_y, cz).blocks_movement() {
            self.y = (below_y + 1) as f64;
            self.vy = 0.0;
            self.on_ground = true;
        } else {
            self.y = next_y;
            self.on_ground = false;
            if self.in_water {
                // Exact EntityLivingBase.java:1224-1225: motionY *= 0.8; motionY -= 0.02;
                self.vy *= 0.8;
                self.vy -= 0.02;
            } else {
                self.vy = (self.vy - VANILLA_GRAVITY) * VANILLA_DRAG_Y;
            }
        }
    }
}

/// Internal adapter connecting `EntityAiTasks` lifecycle callbacks to [`ServerMob`].
struct MobTaskRunner<'a> {
    mob: &'a mut ServerMob,
    world: &'a dyn MobAiWorld,
    events: &'a mut Vec<MobTickEvent>,
}

impl<'a> MobTaskRunner<'a> {
    fn get_player(&self, entity_id: i32) -> Option<&'a PlayerTarget> {
        self.world
            .players()
            .iter()
            .find(|p| p.entity_id == entity_id && p.alive)
    }

    fn melee_reach_sq(&self, target: &PlayerTarget) -> f64 {
        if self.mob.mob_type == MobType::Spider {
            // Exact EntitySpider.AISpiderAttack.func_179512_a: 4.0 + target.width
            4.0 + target.width as f64
        } else {
            // Exact EntityAIAttackOnCollide.func_179512_a: (width * 2)^2 + target.width
            let w2 = (self.mob.stats.width * 2.0) as f64;
            w2 * w2 + target.width as f64
        }
    }
}

impl AiTaskLifecycle for MobTaskRunner<'_> {
    fn should_execute(&mut self, _idx: usize, goal: &AiGoalKind) -> bool {
        match *goal {
            AiGoalKind::Swim => self.mob.in_water || self.mob.in_lava,

            AiGoalKind::CreeperSwell => {
                if self.mob.creeper_state > 0 {
                    return true;
                }
                let Some(tid) = self.mob.attack_target else {
                    return false;
                };
                let Some(target) = self.get_player(tid) else {
                    return false;
                };
                self.mob.distance_sq_to(target.x, target.y, target.z) < 9.0
            }

            AiGoalKind::Panic { .. } => {
                if self.mob.revenge_ticks == 0 && self.mob.fire_ticks == 0 {
                    return false;
                }
                self.mob.pick_random_walkable_target(self.world, 5, 4).is_some()
            }

            AiGoalKind::LeapAtTarget { .. } => {
                if !self.mob.on_ground {
                    return false;
                }
                let Some(tid) = self.mob.attack_target else {
                    return false;
                };
                let Some(target) = self.get_player(tid) else {
                    return false;
                };
                let d2 = self.mob.distance_sq_to(target.x, target.y, target.z);
                (4.0..=16.0).contains(&d2) && next_int(&mut self.mob.rng_state, 5) == 0
            }

            AiGoalKind::AttackOnCollide { speed_mult, .. } => {
                let Some(tid) = self.mob.attack_target else {
                    return false;
                };
                let Some(target) = self.get_player(tid) else {
                    return false;
                };
                let reach_sq = self.melee_reach_sq(target);
                if self.mob.distance_sq_to(target.x, target.y, target.z) <= reach_sq {
                    return true;
                }
                self.mob
                    .try_path_to(self.world, [target.x, target.y, target.z], speed_mult)
            }

            AiGoalKind::ArrowAttack { .. } => self
                .mob
                .attack_target
                .and_then(|id| self.get_player(id))
                .is_some(),

            AiGoalKind::Tempt { tempt_items, .. } => {
                if self.mob.tempt_delay > 0 {
                    return false;
                }
                let Some(player) = self.mob.find_nearest_player(self.world, 10.0) else {
                    return false;
                };
                let matches_item = player
                    .held_item_id
                    .is_some_and(|id| tempt_items.contains(&id));
                if matches_item {
                    self.mob.tempt_target = Some(player.entity_id);
                    true
                } else {
                    false
                }
            }

            AiGoalKind::Wander {
                execution_chance, ..
            } => {
                if self.mob.idle_ticks >= 100 {
                    return false;
                }
                if next_int(&mut self.mob.rng_state, execution_chance.max(1)) != 0 {
                    return false;
                }
                self.mob
                    .pick_random_walkable_target(self.world, 10, 7)
                    .is_some()
            }

            AiGoalKind::WatchClosest {
                max_distance,
                chance,
            } => {
                if next_f32(&mut self.mob.rng_state) >= chance {
                    return false;
                }
                if let Some(p) = self
                    .mob
                    .find_nearest_player(self.world, max_distance as f64)
                {
                    self.mob.watch_target = Some(p.entity_id);
                    true
                } else {
                    false
                }
            }

            AiGoalKind::LookIdle => next_f32(&mut self.mob.rng_state) < 0.02,

            AiGoalKind::EndermanStare => {
                self.mob.mob_type == MobType::Enderman
                    && self.mob.screaming
                    && self.mob.stare_ticks > 0
            }

            AiGoalKind::Custom { .. } => false,
        }
    }

    fn continue_executing(&mut self, _idx: usize, goal: &AiGoalKind) -> bool {
        match *goal {
            AiGoalKind::Swim => self.mob.in_water || self.mob.in_lava,

            AiGoalKind::CreeperSwell => {
                if self.mob.creeper_state > 0 {
                    return true;
                }
                let Some(tid) = self.mob.attack_target else {
                    return false;
                };
                let Some(target) = self.get_player(tid) else {
                    return false;
                };
                self.mob.distance_sq_to(target.x, target.y, target.z) < 9.0
            }

            AiGoalKind::Panic { .. } => {
                self.mob.revenge_ticks > 0
                    || self.mob.fire_ticks > 0
                    || self.mob.current_path.is_some()
            }

            AiGoalKind::LeapAtTarget { .. } => !self.mob.on_ground,

            AiGoalKind::AttackOnCollide { long_memory, .. } => {
                let Some(tid) = self.mob.attack_target else {
                    return false;
                };
                let Some(target) = self.get_player(tid) else {
                    return false;
                };
                let reach_sq = self.melee_reach_sq(target);
                if self.mob.distance_sq_to(target.x, target.y, target.z) <= reach_sq {
                    return true;
                }
                long_memory || self.mob.current_path.is_some()
            }

            AiGoalKind::ArrowAttack { .. } => {
                self.mob
                    .attack_target
                    .and_then(|id| self.get_player(id))
                    .is_some()
                    || self.mob.current_path.is_some()
            }

            AiGoalKind::Tempt { tempt_items, .. } => {
                let Some(pid) = self.mob.tempt_target else {
                    return false;
                };
                let Some(player) = self.get_player(pid) else {
                    return false;
                };
                if self.mob.distance_sq_to(player.x, player.y, player.z) > 100.0 {
                    return false;
                }
                player
                    .held_item_id
                    .is_some_and(|id| tempt_items.contains(&id))
            }

            AiGoalKind::Wander { .. } => self.mob.current_path.is_some(),

            AiGoalKind::WatchClosest { max_distance, .. } => {
                let Some(pid) = self.mob.watch_target else {
                    return false;
                };
                let Some(p) = self.get_player(pid) else {
                    return false;
                };
                self.mob.watch_ticks > 0
                    && self.mob.distance_sq_to(p.x, p.y, p.z)
                        <= (max_distance * max_distance) as f64
            }

            AiGoalKind::LookIdle => self.mob.look_idle_ticks > 0,

            AiGoalKind::EndermanStare => self.mob.stare_ticks > 0 && self.mob.screaming,

            AiGoalKind::Custom { .. } => false,
        }
    }

    fn start_executing(&mut self, _idx: usize, goal: &AiGoalKind) {
        match *goal {
            AiGoalKind::Swim => {}

            AiGoalKind::CreeperSwell => {
                // Stop moving while swelling (`EntityAICreeperSwell.startExecuting`).
                self.mob.current_path = None;
            }

            AiGoalKind::Panic { speed_mult } => {
                self.mob.active_speed_mult = speed_mult;
                if let Some(dest) = self.mob.pick_random_walkable_target(self.world, 5, 4) {
                    self.mob.try_path_to(
                        self.world,
                        [dest[0] as f64 + 0.5, dest[1] as f64, dest[2] as f64 + 0.5],
                        speed_mult,
                    );
                }
            }

            AiGoalKind::LeapAtTarget { leap_motion_y } => {
                if let Some(tid) = self.mob.attack_target {
                    if let Some(target) = self.get_player(tid) {
                        let dx = target.x - self.mob.x;
                        let dz = target.z - self.mob.z;
                        let dist = (dx * dx + dz * dz).sqrt().max(1e-6);
                        // Exact EntityAILeapAtTarget.startExecuting formula:
                        self.mob.vx += dx / dist * 0.5 * 0.8 + self.mob.vx * 0.2;
                        self.mob.vz += dz / dist * 0.5 * 0.8 + self.mob.vz * 0.2;
                        self.mob.vy = leap_motion_y;
                        self.mob.on_ground = false;
                        self.events.push(MobTickEvent::Leap {
                            mob_id: self.mob.entity_id,
                            vx: self.mob.vx,
                            vy: self.mob.vy,
                            vz: self.mob.vz,
                        });
                    }
                }
            }

            AiGoalKind::AttackOnCollide { speed_mult, .. } => {
                self.mob.active_speed_mult = speed_mult;
                self.mob.repath_delay = 0;
            }

            AiGoalKind::ArrowAttack { speed_mult, .. } => {
                self.mob.active_speed_mult = speed_mult;
            }

            AiGoalKind::Tempt { speed_mult, .. } => {
                self.mob.active_speed_mult = speed_mult;
            }

            AiGoalKind::Wander { speed_mult, .. } => {
                self.mob.active_speed_mult = speed_mult;
                if let Some(dest) = self.mob.pick_random_walkable_target(self.world, 10, 7) {
                    self.mob.try_path_to(
                        self.world,
                        [dest[0] as f64 + 0.5, dest[1] as f64, dest[2] as f64 + 0.5],
                        speed_mult,
                    );
                }
            }

            AiGoalKind::WatchClosest { .. } => {
                self.mob.watch_ticks = 40 + next_int(&mut self.mob.rng_state, 40);
            }

            AiGoalKind::LookIdle => {
                let angle = std::f64::consts::TAU * next_f64(&mut self.mob.rng_state);
                self.mob.look_idle_dir = [angle.cos(), angle.sin()];
                self.mob.look_idle_ticks = 20 + next_int(&mut self.mob.rng_state, 20);
            }

            AiGoalKind::EndermanStare => {
                self.mob.current_path = None;
            }

            AiGoalKind::Custom { .. } => {}
        }
    }

    fn reset_task(&mut self, _idx: usize, goal: &AiGoalKind) {
        match *goal {
            AiGoalKind::AttackOnCollide { .. } => {
                self.mob.current_path = None;
                self.mob.active_speed_mult = 1.0;
            }
            AiGoalKind::ArrowAttack { .. } => {
                self.mob.arrow_see_ticks = 0;
                self.mob.arrow_cooldown = -1;
                self.mob.current_path = None;
                self.mob.active_speed_mult = 1.0;
            }
            AiGoalKind::Tempt { .. } => {
                self.mob.tempt_target = None;
                self.mob.current_path = None;
                self.mob.tempt_delay = 100;
                self.mob.active_speed_mult = 1.0;
            }
            AiGoalKind::Panic { .. } | AiGoalKind::Wander { .. } => {
                self.mob.current_path = None;
                self.mob.active_speed_mult = 1.0;
            }
            AiGoalKind::WatchClosest { .. } => {
                self.mob.watch_target = None;
                self.mob.watch_ticks = 0;
            }
            AiGoalKind::LookIdle => {
                self.mob.look_idle_ticks = 0;
            }
            AiGoalKind::CreeperSwell | AiGoalKind::Swim | AiGoalKind::LeapAtTarget { .. } | AiGoalKind::EndermanStare | AiGoalKind::Custom { .. } => {}
        }
    }

    fn update_task(&mut self, _idx: usize, goal: &AiGoalKind) {
        match *goal {
            AiGoalKind::Swim => {
                // Exact EntityAISwimming.updateTask -> EntityLivingBase.handleJumpWater (EntityLivingBase.java:1115):
                // 80% chance per tick to add uncapped 0.03999999910593033.
                if next_f32(&mut self.mob.rng_state) < 0.8 {
                    self.mob.vy += 0.03999999910593033;
                }
            }

            AiGoalKind::CreeperSwell => {
                let target = self
                    .mob
                    .attack_target
                    .and_then(|id| self.get_player(id));
                match target {
                    None => self.mob.creeper_state = -1,
                    Some(t) => {
                        let d2 = self.mob.distance_sq_to(t.x, t.y, t.z);
                        let can_see = self.world.can_see(
                            self.mob.eye_pos(),
                            [t.x, t.y + t.eye_height as f64, t.z],
                        );
                        if d2 > 49.0 || !can_see {
                            self.mob.creeper_state = -1;
                        } else {
                            self.mob.creeper_state = 1;
                            self.mob.face_point(t.x, t.y + t.eye_height as f64, t.z, 30.0, 30.0);
                        }
                    }
                }
            }

            AiGoalKind::Panic { speed_mult } => {
                self.mob.active_speed_mult = speed_mult;
                if self.mob.current_path.is_none()
                    && (self.mob.revenge_ticks > 0 || self.mob.fire_ticks > 0)
                {
                    if let Some(dest) = self.mob.pick_random_walkable_target(self.world, 5, 4) {
                        self.mob.try_path_to(
                            self.world,
                            [dest[0] as f64 + 0.5, dest[1] as f64, dest[2] as f64 + 0.5],
                            speed_mult,
                        );
                    }
                }
            }

            AiGoalKind::AttackOnCollide {
                speed_mult,
                long_memory,
            } => {
                let Some(tid) = self.mob.attack_target else {
                    return;
                };
                let Some(target) = self.get_player(tid) else {
                    return;
                };

                self.mob
                    .face_point(target.x, target.y + target.eye_height as f64, target.z, 30.0, 30.0);

                let d2 = self.mob.distance_sq_to(target.x, target.y, target.z);
                let reach_sq = self.melee_reach_sq(target);
                let can_see = self.world.can_see(
                    self.mob.eye_pos(),
                    [target.x, target.y + target.eye_height as f64, target.z],
                );

                self.mob.repath_delay = self.mob.repath_delay.saturating_sub(1);
                let last = self.mob.last_target_pos;
                let target_moved_sq = (target.x - last[0]).powi(2)
                    + (target.y - last[1]).powi(2)
                    + (target.z - last[2]).powi(2);

                if (long_memory || can_see)
                    && self.mob.repath_delay == 0
                    && ((last[0] == 0.0 && last[1] == 0.0 && last[2] == 0.0)
                        || target_moved_sq >= 1.0
                        || self.mob.current_path.is_none()
                        || next_f32(&mut self.mob.rng_state) < 0.05)
                {
                    self.mob.last_target_pos = [target.x, target.y, target.z];
                    let mut delay = 4 + next_int(&mut self.mob.rng_state, 7);
                    if d2 > 1024.0 {
                        delay += 10;
                    } else if d2 > 256.0 {
                        delay += 5;
                    }
                    if !self
                        .mob
                        .try_path_to(self.world, [target.x, target.y, target.z], speed_mult)
                    {
                        delay += 15;
                    }
                    self.mob.repath_delay = delay;
                }

                self.mob.melee_attack_cooldown = self.mob.melee_attack_cooldown.saturating_sub(1);
                if d2 <= reach_sq
                    && self.mob.melee_attack_cooldown == 0
                    && self.mob.stats.attack_damage > 0.0
                {
                    self.mob.melee_attack_cooldown = 20;
                    self.events.push(MobTickEvent::MeleeAttack {
                        attacker_id: self.mob.entity_id,
                        target_id: target.entity_id,
                        damage: self.mob.stats.attack_damage,
                    });
                }
            }

            AiGoalKind::ArrowAttack {
                speed_mult,
                min_cooldown,
                max_cooldown,
                max_range,
            } => {
                let Some(tid) = self.mob.attack_target else {
                    return;
                };
                let Some(target) = self.get_player(tid) else {
                    return;
                };

                let d2 = self.mob.distance_sq_to(target.x, target.y, target.z);
                let max_range_sq = (max_range * max_range) as f64;
                let can_see = self.world.can_see(
                    self.mob.eye_pos(),
                    [target.x, target.y + target.eye_height as f64, target.z],
                );

                if can_see {
                    self.mob.arrow_see_ticks = self.mob.arrow_see_ticks.saturating_add(1);
                } else {
                    self.mob.arrow_see_ticks = 0;
                }

                if d2 <= max_range_sq && self.mob.arrow_see_ticks >= 20 {
                    // Exact 1.8.9 EntityAIArrowAttack.java:72-76: clear path and stand still (no 1.9+ strafing).
                    self.mob.current_path = None;
                } else if self.mob.current_path.is_none() {
                    self.mob
                        .try_path_to(self.world, [target.x, target.y, target.z], speed_mult);
                }

                self.mob
                    .face_point(target.x, target.y + target.eye_height as f64, target.z, 30.0, 30.0);

                // Exact EntityAIArrowAttack cooldown interpolation in [min_cooldown, max_cooldown] (20..=60).
                let dist = d2.sqrt() as f32;
                let ratio = (dist / max_range).clamp(0.0, 1.0);
                let next_cd = (ratio * (max_cooldown - min_cooldown) as f32 + min_cooldown as f32)
                    .floor() as i32;

                self.mob.arrow_cooldown -= 1;
                if self.mob.arrow_cooldown == 0 {
                    if d2 <= max_range_sq && can_see {
                        let power = ratio.clamp(0.1, 1.0);
                        // Exact 1.8.9 EntitySkeleton.java:256:
                        // distanceFactor * 2.0 + rand.nextGaussian() * 0.25 + difficultyId * 0.11
                        let difficulty_id = self.world.difficulty_id();
                        let damage = ((power * 2.0_f32) as f64
                            + next_gaussian(&mut self.mob.rng_state) * 0.25
                            + ((difficulty_id as f32) * 0.11_f32) as f64) as f32;
                        self.events.push(MobTickEvent::ShootArrow {
                            shooter_id: self.mob.entity_id,
                            target_id: target.entity_id,
                            velocity_scale: power,
                            damage,
                        });
                        self.mob.arrow_cooldown = next_cd.clamp(min_cooldown as i32, max_cooldown as i32);
                    }
                } else if self.mob.arrow_cooldown < 0 {
                    self.mob.arrow_cooldown = next_cd.clamp(min_cooldown as i32, max_cooldown as i32);
                }
            }

            AiGoalKind::Tempt { speed_mult, .. } => {
                let Some(pid) = self.mob.tempt_target else {
                    return;
                };
                let Some(player) = self.get_player(pid) else {
                    return;
                };
                self.mob.face_point(
                    player.x,
                    player.y + player.eye_height as f64,
                    player.z,
                    30.0,
                    40.0,
                );
                // Exact EntityAITempt.updateTask: stop within 2.5 blocks (dist_sq < 6.25).
                if self.mob.distance_sq_to(player.x, player.y, player.z) < 6.25 {
                    self.mob.current_path = None;
                } else {
                    let last = self.mob.last_target_pos;
                    let moved_sq = (player.x - last[0]).powi(2)
                        + (player.y - last[1]).powi(2)
                        + (player.z - last[2]).powi(2);
                    if self.mob.current_path.is_none() || moved_sq >= 1.0 {
                        self.mob.last_target_pos = [player.x, player.y, player.z];
                        self.mob
                            .try_path_to(self.world, [player.x, player.y, player.z], speed_mult);
                    }
                }
            }

            AiGoalKind::WatchClosest { .. } => {
                if let Some(pid) = self.mob.watch_target {
                    if let Some(p) = self.get_player(pid) {
                        self.mob
                            .face_point(p.x, p.y + p.eye_height as f64, p.z, 10.0, 40.0);
                    }
                }
                self.mob.watch_ticks = self.mob.watch_ticks.saturating_sub(1);
            }

            AiGoalKind::LookIdle => {
                let [lx, lz] = self.mob.look_idle_dir;
                self.mob.face_point(
                    self.mob.x + lx,
                    self.mob.y + self.mob.stats.eye_height as f64,
                    self.mob.z + lz,
                    10.0,
                    40.0,
                );
                self.mob.look_idle_ticks = self.mob.look_idle_ticks.saturating_sub(1);
            }

            AiGoalKind::EndermanStare => {
                if let Some(tid) = self.mob.attack_target {
                    if let Some(target) = self.get_player(tid) {
                        self.mob.face_point(
                            target.x,
                            target.y + target.eye_height as f64,
                            target.z,
                            10.0,
                            10.0,
                        );
                    }
                }
                self.mob.stare_ticks = self.mob.stare_ticks.saturating_sub(1);
            }

            AiGoalKind::Wander { .. } | AiGoalKind::LeapAtTarget { .. } | AiGoalKind::Custom { .. } => {}
        }
    }
}

// ===========================================================================
// 4. Vanilla 1.8.9 Mob Spawning & Despawning Rules (SpawnerAnimals)
// ===========================================================================

/// Vanilla 1.8.9 `SpawnerAnimals` & `EntityLiving.despawnEntity` configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnerConfig {
    /// Minimum distance from any player in blocks (`24.0` -> `576.0` squared).
    pub min_player_distance: f64,
    /// Maximum distance from nearest player in blocks (`128.0` -> `16384.0` squared, instant despawn beyond).
    pub max_player_distance: f64,
    /// Distance beyond which idle mobs may randomly despawn (`32.0` -> `1024.0` squared).
    pub soft_despawn_distance: f64,
    /// Idle ticks before random soft despawn begins (`600` ticks = 30 seconds).
    pub despawn_idle_ticks: u32,
    /// Maximum combined light level for hostile mob spawns (`7`, `<= 7`).
    pub hostile_max_light: u8,
    /// Minimum combined light level for passive creature spawns (`9`, `> 8`).
    pub creature_min_light: u8,
    /// Vanilla chunk radius around each player (`8` -> `17x17 = 289` chunks).
    pub eligible_chunk_radius: i32,
    /// Vanilla mob cap divisor (`289` = `17 * 17`).
    pub mob_count_divisor: usize,
    /// Optional world spawn point; vanilla forbids natural spawns within `24.0` blocks of it.
    pub world_spawn: Option<[f64; 3]>,
}

impl Default for SpawnerConfig {
    fn default() -> Self {
        Self {
            min_player_distance: 24.0,
            max_player_distance: 128.0,
            soft_despawn_distance: 32.0,
            despawn_idle_ticks: 600,
            hostile_max_light: 7,
            creature_min_light: 9,
            eligible_chunk_radius: 8,
            mob_count_divisor: MOB_COUNT_DIV,
            world_spawn: None,
        }
    }
}

impl SpawnerConfig {
    /// Compute the effective mob cap for `category` across `eligible_chunks` loaded chunks.
    #[inline]
    pub fn effective_cap(&self, category: MobCategory, eligible_chunks: usize) -> usize {
        let div = self.mob_count_divisor.max(1);
        category.vanilla_cap() * eligible_chunks / div
    }
}

/// Specific reason a candidate mob spawn position failed vanilla 1.8.9 rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpawnRejectReason {
    PeacefulDifficulty,
    CategoryCapReached,
    TooCloseToPlayer,
    TooFarFromPlayer,
    TooCloseToWorldSpawn,
    InvalidSurface,
    NotGrassForCreature,
    ObstructedSpace,
    InvalidLightLevel,
    InvalidWaterColumn,
}

/// Detailed vanilla 1.8.9 spawn validity check (`SpawnerAnimals` + `EntityMob` + `EntityAnimal`).
#[cfg(test)]
fn check_spawn_mob_at(
    world: &dyn MobAiWorld,
    category: MobCategory,
    pos: [i32; 3],
    current_category_count: usize,
    eligible_chunks: usize,
    config: &SpawnerConfig,
) -> Result<(), SpawnRejectReason> {
    if category == MobCategory::Hostile && world.is_peaceful() {
        return Err(SpawnRejectReason::PeacefulDifficulty);
    }

    // 1. Vanilla mob cap check (`70` Hostile, `10` Creature, `15` Ambient, `5` Water per 289 chunks).
    let cap = config.effective_cap(category, eligible_chunks);
    if current_category_count >= cap {
        return Err(SpawnRejectReason::CategoryCapReached);
    }

    // 2. Player distance ring check (`24.0..=128.0` blocks).
    let sx = pos[0] as f64 + 0.5;
    let sy = pos[1] as f64;
    let sz = pos[2] as f64 + 0.5;
    let min_sq = config.min_player_distance * config.min_player_distance;
    let max_sq = config.max_player_distance * config.max_player_distance;

    let mut nearest_sq = f64::INFINITY;
    for p in world.players() {
        if !p.alive {
            continue;
        }
        let dx = p.x - sx;
        let dy = p.y - sy;
        let dz = p.z - sz;
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 < min_sq {
            return Err(SpawnRejectReason::TooCloseToPlayer);
        }
        if d2 < nearest_sq {
            nearest_sq = d2;
        }
    }
    if nearest_sq > max_sq {
        return Err(SpawnRejectReason::TooFarFromPlayer);
    }

    // Optional world spawn exclusion sphere (`SpawnerAnimals.java:85`: `distanceSq < 576.0`).
    if let Some(ws) = config.world_spawn {
        let dx = ws[0] - sx;
        let dy = ws[1] - sy;
        let dz = ws[2] - sz;
        if dx * dx + dy * dy + dz * dz < min_sq {
            return Err(SpawnRejectReason::TooCloseToWorldSpawn);
        }
    }

    // 3. Surface & clearance check (`SpawnerAnimals.canCreatureTypeSpawnAtLocation`).
    let [x, y, z] = pos;
    let below = world.path_block_at(x, y - 1, z);
    let feet = world.path_block_at(x, y, z);
    let head = world.path_block_at(x, y + 1, z);

    if category == MobCategory::Water {
        if feet != PathBlockKind::Water
            || below != PathBlockKind::Water
            || head.blocks_movement()
        {
            return Err(SpawnRejectReason::InvalidWaterColumn);
        }
        return Ok(());
    }

    if !below.is_solid_support() || world.is_bedrock_or_barrier_at(x, y - 1, z) {
        return Err(SpawnRejectReason::InvalidSurface);
    }

    if feet != PathBlockKind::Air || head != PathBlockKind::Air {
        return Err(SpawnRejectReason::ObstructedSpace);
    }

    // 4. Category-specific surface & light level rules.
    let light = world.combined_light_at(x, y, z);
    match category {
        MobCategory::Hostile => {
            if light > config.hostile_max_light {
                return Err(SpawnRejectReason::InvalidLightLevel);
            }
        }
        MobCategory::Creature => {
            if !world.is_grass_at(x, y - 1, z) {
                return Err(SpawnRejectReason::NotGrassForCreature);
            }
            if light < config.creature_min_light {
                return Err(SpawnRejectReason::InvalidLightLevel);
            }
        }
        MobCategory::Ambient => {
            if light > config.hostile_max_light {
                return Err(SpawnRejectReason::InvalidLightLevel);
            }
        }
        MobCategory::Water => {}
    }

    Ok(())
}

/// Convenience boolean wrapper around [`check_spawn_mob_at`].
#[cfg(test)]
#[inline]
fn can_spawn_mob_at(
    world: &dyn MobAiWorld,
    category: MobCategory,
    pos: [i32; 3],
    current_category_count: usize,
    eligible_chunks: usize,
    config: &SpawnerConfig,
) -> bool {
    check_spawn_mob_at(world, category, pos, current_category_count, eligible_chunks, config)
        .is_ok()
}

/// Outcome of vanilla 1.8.9 `EntityLiving.despawnEntity()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DespawnDecision {
    Keep,
    /// Instant despawn when `dist > 128.0` (`dist_sq > 16384.0`).
    InstantDespawn,
    /// Probabilistic soft despawn when `dist > 32.0`, `idle_ticks > 600`, and `rand(800) == 0`.
    RandomDespawn,
}

/// Evaluate exact vanilla 1.8.9 `EntityLiving.despawnEntity()` distance rules.
pub fn evaluate_despawn(
    mob_type: MobType,
    persistent: bool,
    pos: [f64; 3],
    idle_ticks: u32,
    players: &[PlayerTarget],
    config: &SpawnerConfig,
    rng_next_u32: impl FnOnce() -> u32,
) -> DespawnDecision {
    if persistent || !mob_type.can_despawn() || players.is_empty() {
        return DespawnDecision::Keep;
    }

    let mut nearest_sq = f64::INFINITY;
    for p in players {
        let dx = p.x - pos[0];
        let dy = p.y - pos[1];
        let dz = p.z - pos[2];
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 < nearest_sq {
            nearest_sq = d2;
        }
    }

    if !nearest_sq.is_finite() {
        return DespawnDecision::Keep;
    }

    let instant_sq = config.max_player_distance * config.max_player_distance;
    if nearest_sq > instant_sq {
        return DespawnDecision::InstantDespawn;
    }

    let soft_sq = config.soft_despawn_distance * config.soft_despawn_distance;
    if idle_ticks > config.despawn_idle_ticks
        && nearest_sq > soft_sq
        && (rng_next_u32() % 800) == 0
    {
        return DespawnDecision::RandomDespawn;
    }

    DespawnDecision::Keep
}

// ===========================================================================
// Comprehensive Unit Tests (Vanilla 1.8.9 1-to-1 Verification)
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Lightweight flat-world test harness with custom block overrides, light, and players.
    struct TestWorld {
        ground_y: i32,
        blocks: HashMap<[i32; 3], PathBlockKind>,
        grass_surface: bool,
        bedrock_cells: HashMap<[i32; 3], bool>,
        daytime: bool,
        sky_light: u8,
        block_light: u8,
        peaceful: bool,
        players: Vec<PlayerTarget>,
    }

    impl TestWorld {
        fn flat(ground_y: i32) -> Self {
            Self {
                ground_y,
                blocks: HashMap::new(),
                grass_surface: false,
                bedrock_cells: HashMap::new(),
                daytime: false,
                sky_light: 15,
                block_light: 0,
                peaceful: false,
                players: Vec::new(),
            }
        }

        fn set_block(&mut self, x: i32, y: i32, z: i32, kind: PathBlockKind) {
            self.blocks.insert([x, y, z], kind);
        }

        fn set_bedrock(&mut self, x: i32, y: i32, z: i32) {
            self.blocks.insert([x, y, z], PathBlockKind::Solid);
            self.bedrock_cells.insert([x, y, z], true);
        }
    }

    impl PathWorld for TestWorld {
        fn path_block_at(&self, x: i32, y: i32, z: i32) -> PathBlockKind {
            if let Some(&kind) = self.blocks.get(&[x, y, z]) {
                return kind;
            }
            if y <= self.ground_y {
                PathBlockKind::Solid
            } else {
                PathBlockKind::Air
            }
        }
    }

    impl MobAiWorld for TestWorld {
        fn is_daytime(&self) -> bool {
            self.daytime
        }

        fn sky_light_at(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            self.sky_light
        }

        fn block_light_at(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            self.block_light
        }

        fn players(&self) -> &[PlayerTarget] {
            &self.players
        }

        fn is_grass_at(&self, _x: i32, y: i32, _z: i32) -> bool {
            self.grass_surface && y == self.ground_y
        }

        fn is_bedrock_or_barrier_at(&self, x: i32, y: i32, z: i32) -> bool {
            self.bedrock_cells.get(&[x, y, z]).copied().unwrap_or(false)
        }

        fn is_peaceful(&self) -> bool {
            self.peaceful
        }
    }

    // --- 1. A* Pathfinding Tests ---

    #[test]
    fn astar_paths_around_solid_wall() {
        let mut world = TestWorld::flat(63);
        // Build a 2-block-tall wall at x = 3 from z = -2..=2 (opening at z = 3).
        for z in -2..=2 {
            world.set_block(3, 64, z, PathBlockKind::Solid);
            world.set_block(3, 65, z, PathBlockKind::Solid);
        }

        let pf = PathFinder::for_mob(0.6, 1.95, 32.0);
        let path = pf
            .find_path(&world, [0, 64, 0], [6, 64, 0], false, false)
            .expect("should find path around wall");
        assert!(path.reached_goal);
        assert_eq!(path.nodes.first().unwrap().coords(), [0, 64, 0]);
        assert_eq!(path.nodes.last().unwrap().coords(), [6, 64, 0]);

        // Must never pass through any wall block.
        for node in &path.nodes {
            assert_ne!(
                world.path_block_at(node.x, node.y, node.z),
                PathBlockKind::Solid
            );
            assert_ne!(
                world.path_block_at(node.x, node.y + 1, node.z),
                PathBlockKind::Solid
            );
        }
        // Detour goes around z = -3 or z = 3.
        assert!(path.nodes.iter().any(|n| n.z.abs() >= 3));
    }

    #[test]
    fn astar_steps_up_one_block_ledge_and_respects_headroom() {
        let mut world = TestWorld::flat(63);
        // Raised platform at x >= 2, y = 64 (so walking height is 65).
        for x in 2..=6 {
            for z in -2..=2 {
                world.set_block(x, 64, z, PathBlockKind::Solid);
            }
        }

        let pf = PathFinder::for_mob(0.6, 1.95, 32.0);
        let path = pf
            .find_path(&world, [0, 64, 0], [4, 65, 0], false, false)
            .expect("should step up 1-block ledge");
        assert!(path.reached_goal);
        assert!(path.nodes.iter().any(|n| n.y == 65));

        // Now place a low ceiling at y = 66 above the entire approach (blocks 2-block-tall step-up!).
        for x in -1..=6 {
            for z in -3..=3 {
                world.set_block(x, 66, z, PathBlockKind::Solid);
            }
        }
        let blocked = pf.find_path(&world, [0, 64, 0], [4, 65, 0], false, false);
        assert!(
            blocked.is_none() || !blocked.unwrap().reached_goal,
            "2-block-tall mob must not step up when ceiling blocks headroom"
        );
    }

    #[test]
    fn astar_drops_safely_up_to_3_blocks_and_refuses_4_block_cliff() {
        // Test 3-block safe drop (from y = 67 down to y = 64).
        let mut world3 = TestWorld::flat(63);
        // High ledge at x <= 1, top solid at y = 66 (standing at y = 67).
        for x in -2..=1 {
            for z in -2..=2 {
                for y in 64..=66 {
                    world3.set_block(x, y, z, PathBlockKind::Solid);
                }
            }
        }
        let pf = PathFinder::for_mob(0.6, 1.95, 32.0);
        let drop3 = pf
            .find_path(&world3, [0, 67, 0], [4, 64, 0], false, false)
            .expect("3-block drop must be traversable");
        assert!(drop3.reached_goal);

        // Test 4-block unsafe drop (from y = 68 down to y = 64) with max_fall_height = 3.
        let mut world4 = TestWorld::flat(63);
        for x in -4..=1 {
            for z in -4..=4 {
                for y in 64..=67 {
                    world4.set_block(x, y, z, PathBlockKind::Solid);
                }
            }
        }
        // Surround perimeter with 2-tall walls except the 4-block drop edge at x = 2.
        let drop4 = pf.find_path(&world4, [0, 68, 0], [4, 64, 0], false, false);
        assert!(
            drop4.is_none() || !drop4.unwrap().reached_goal,
            "4-block cliff must be rejected with default max_fall_height = 3"
        );
    }

    #[test]
    fn astar_avoids_lava_hazard_and_respects_node_budget() {
        let mut world = TestWorld::flat(63);
        // Lava trench across x = 2 for z = -2..=2, with safe bridge at z = 3.
        for z in -2..=2 {
            world.set_block(2, 63, z, PathBlockKind::Hazard);
            world.set_block(2, 64, z, PathBlockKind::Hazard);
        }

        let pf = PathFinder::for_mob(0.6, 1.95, 32.0);
        let path = pf
            .find_path(&world, [0, 64, 0], [4, 64, 0], false, false)
            .expect("should route around lava");
        assert!(path.reached_goal);
        for node in &path.nodes {
            assert_ne!(
                world.path_block_at(node.x, node.y, node.z),
                PathBlockKind::Hazard
            );
            assert_ne!(
                world.path_block_at(node.x, node.y - 1, node.z),
                PathBlockKind::Hazard
            );
        }

        // Verify node budget cap cleanly terminates impossible enclosed goal.
        let mut sealed = TestWorld::flat(63);
        for x in 4..=6 {
            for z in -1..=1 {
                if x == 5 && z == 0 {
                    continue;
                }
                sealed.set_block(x, 64, z, PathBlockKind::Solid);
                sealed.set_block(x, 65, z, PathBlockKind::Solid);
            }
        }
        let capped_pf = PathFinder::new(PathFinderConfig {
            max_nodes: 32,
            ..PathFinderConfig::default()
        });
        let res = capped_pf.find_path(&sealed, [0, 64, 0], [5, 64, 0], false, false);
        if let Some(p) = res {
            assert!(!p.reached_goal);
        }
    }

    #[test]
    fn astar_swims_across_water_when_allowed_and_avoids_when_configured() {
        let mut world = TestWorld::flat(63);
        for z in -3..=3 {
            world.set_block(2, 63, z, PathBlockKind::Water);
            world.set_block(2, 64, z, PathBlockKind::Water);
        }

        let swimmer = PathFinder::new(PathFinderConfig {
            avoids_water: false,
            can_swim: true,
            ..PathFinderConfig::default()
        });
        let swim_path = swimmer
            .find_path(&world, [0, 64, 0], [4, 64, 0], false, false)
            .expect("swimming mob should cross water");
        assert!(swim_path.reached_goal);
        assert!(
            swim_path
                .nodes
                .iter()
                .any(|n| world.path_block_at(n.x, n.y, n.z) == PathBlockKind::Water)
        );

        let hydrophobic = PathFinder::new(PathFinderConfig {
            avoids_water: true,
            can_swim: true,
            ..PathFinderConfig::default()
        });
        let dry_path = hydrophobic
            .find_path(&world, [0, 64, 0], [4, 64, 0], false, false)
            .expect("water-avoiding mob should detour around water");
        assert!(dry_path.reached_goal);
        assert!(
            dry_path
                .nodes
                .iter()
                .all(|n| world.path_block_at(n.x, n.y, n.z) != PathBlockKind::Water)
        );
    }

    // --- 2. Mutex-Bitmask AI Scheduler Tests ---

    #[test]
    fn mutex_scheduler_allows_compatible_and_preempts_lower_priority() {
        struct MockRunner {
            want_high_move: bool,
            want_low_move: bool,
            want_look: bool,
            starts: Vec<u16>,
            resets: Vec<u16>,
            updates: Vec<u16>,
        }

        impl AiTaskLifecycle for MockRunner {
            fn should_execute(&mut self, _idx: usize, goal: &AiGoalKind) -> bool {
                match *goal {
                    AiGoalKind::Custom { id: 1, .. } => self.want_high_move,
                    AiGoalKind::Custom { id: 2, .. } => self.want_look,
                    AiGoalKind::Custom { id: 3, .. } => self.want_low_move,
                    _ => false,
                }
            }
            fn continue_executing(&mut self, idx: usize, goal: &AiGoalKind) -> bool {
                self.should_execute(idx, goal)
            }
            fn start_executing(&mut self, _idx: usize, goal: &AiGoalKind) {
                if let AiGoalKind::Custom { id, .. } = *goal {
                    self.starts.push(id);
                }
            }
            fn reset_task(&mut self, _idx: usize, goal: &AiGoalKind) {
                if let AiGoalKind::Custom { id, .. } = *goal {
                    self.resets.push(id);
                }
            }
            fn update_task(&mut self, _idx: usize, goal: &AiGoalKind) {
                if let AiGoalKind::Custom { id, .. } = *goal {
                    self.updates.push(id);
                }
            }
        }

        let mut tasks = EntityAiTasks::with_tick_rate(1);
        tasks.add_task(
            5,
            AiGoalKind::Custom {
                id: 3,
                mutex_bits: AiMutexFlags::MOVE,
                interruptible: true,
            },
        );
        tasks.add_task(
            2,
            AiGoalKind::Custom {
                id: 2,
                mutex_bits: AiMutexFlags::LOOK,
                interruptible: true,
            },
        );
        tasks.add_task(
            1,
            AiGoalKind::Custom {
                id: 1,
                mutex_bits: AiMutexFlags::MOVE,
                interruptible: true,
            },
        );

        let mut runner = MockRunner {
            want_high_move: false,
            want_low_move: true,
            want_look: true,
            starts: Vec::new(),
            resets: Vec::new(),
            updates: Vec::new(),
        };

        // Tick 1: LOOK (id=2) and low-priority MOVE (id=3) are compatible -> both run simultaneously!
        tasks.on_update_tasks(&mut runner);
        assert_eq!(runner.starts, vec![2, 3]);
        assert_eq!(runner.updates, vec![2, 3]);

        // Tick 2: High-priority MOVE (id=1) activates -> preempts low-priority MOVE (id=3), keeps LOOK (id=2)!
        runner.want_high_move = true;
        runner.updates.clear();
        tasks.on_update_tasks(&mut runner);
        assert!(runner.starts.contains(&1));
        assert_eq!(runner.resets, vec![3]);
        assert_eq!(runner.updates, vec![1, 2]);
    }

    // --- 3. Mob Behavior Tests ---

    #[test]
    fn zombie_chases_attacks_and_burns_in_daylight_unless_helmet_or_water() {
        let mut world = TestWorld::flat(63);
        world.daytime = false;
        world.players.push(PlayerTarget::new(1, 5.0, 64.0, 0.0));

        let mut zombie = ServerMob::new(100, MobType::Zombie, 0.0, 64.0, 0.0);
        assert_eq!(zombie.stats.follow_range, 35.0);
        assert_eq!(zombie.stats.movement_speed, 0.23);
        assert_eq!(zombie.stats.attack_damage, 3.0);

        let mut landed_hit = false;
        for _ in 0..40 {
            let evs = zombie.tick(&world);
            if evs.iter().any(|e| {
                matches!(
                    e,
                    MobTickEvent::MeleeAttack {
                        target_id: 1,
                        damage,
                        ..
                    } if (*damage - 3.0).abs() < 1e-6
                )
            }) {
                landed_hit = true;
                break;
            }
        }
        assert!(zombie.x > 1.0, "zombie should move toward target");
        assert!(landed_hit, "zombie should land 3.0-damage melee attack");

        // Daylight burning test: sky_light = 15 (> 12), daytime, no helmet, not in water.
        world.daytime = true;
        world.sky_light = 15;
        world.players.clear();

        let mut sun_zombie = ServerMob::new(101, MobType::Zombie, 0.0, 64.0, 0.0).with_seed(42);
        assert!(sun_zombie.should_burn_in_daylight(&world));
        let mut ignited = false;
        for _ in 0..120 {
            let evs = sun_zombie.tick(&world);
            if evs.iter().any(|e| matches!(e, MobTickEvent::SetOnFire { .. })) {
                ignited = true;
                break;
            }
        }
        assert!(ignited, "barehead zombie in daytime sky_light=15 must ignite");

        // Helmet protects from sunburn.
        let mut helmet_zombie = ServerMob::new(102, MobType::Zombie, 0.0, 64.0, 0.0).with_seed(42);
        helmet_zombie.has_helmet = true;
        assert!(!helmet_zombie.should_burn_in_daylight(&world));
        for _ in 0..120 {
            let evs = helmet_zombie.tick(&world);
            assert!(
                !evs.iter().any(|e| matches!(e, MobTickEvent::SetOnFire { .. })),
                "zombie with helmet must not burn"
            );
        }

        // Water protects from sunburn.
        world.set_block(10, 64, 0, PathBlockKind::Water);
        let mut water_zombie = ServerMob::new(103, MobType::Zombie, 10.5, 64.0, 0.5).with_seed(42);
        for _ in 0..120 {
            let evs = water_zombie.tick(&world);
            assert!(
                !evs.iter().any(|e| matches!(e, MobTickEvent::SetOnFire { .. })),
                "zombie in water must not burn"
            );
        }
    }

    #[test]
    fn creeper_exact_30_tick_fuse_explodes_and_cancels_when_player_escapes() {
        let mut world = TestWorld::flat(63);
        world.players.push(PlayerTarget::new(1, 2.0, 64.0, 0.0));

        // Part A: Player stays < 3 blocks -> explodes on exact tick 30 with radius 3.0.
        let mut creeper = ServerMob::new(200, MobType::Creeper, 0.0, 64.0, 0.0);
        let mut primed_tick = None;
        let mut explode_tick = None;
        let mut explode_radius = 0.0;

        for tick in 1..=40 {
            let evs = creeper.tick(&world);
            for ev in evs {
                match ev {
                    MobTickEvent::CreeperPrimed { .. } => primed_tick = Some(tick),
                    MobTickEvent::Explode { radius, .. } => {
                        explode_tick = Some(tick);
                        explode_radius = radius;
                    }
                    _ => {}
                }
            }
            if explode_tick.is_some() {
                break;
            }
        }
        assert_eq!(primed_tick, Some(1));
        assert_eq!(explode_tick, Some(30), "creeper must explode on exact 30th tick");
        assert!((explode_radius - 3.0).abs() < 1e-6);
        assert!(!creeper.alive);

        // Part B: Player runs beyond 7.0 blocks after 15 ticks -> fuse cancels back to 0!
        let mut creeper2 = ServerMob::new(201, MobType::Creeper, 0.0, 64.0, 0.0);
        for _ in 0..15 {
            let evs = creeper2.tick(&world);
            assert!(!evs.iter().any(|e| matches!(e, MobTickEvent::Explode { .. })));
        }
        assert_eq!(creeper2.time_since_ignited, 15);
        assert_eq!(creeper2.creeper_state, 1);

        // Move player to distance 9.0 (> 7.0) and verify swell reverses cleanly to 0.
        world.players[0].x = 9.0;
        for _ in 0..20 {
            let evs = creeper2.tick(&world);
            assert!(!evs.iter().any(|e| matches!(e, MobTickEvent::Explode { .. })));
        }
        assert!(creeper2.alive);
        assert_eq!(creeper2.creeper_state, -1);
        assert_eq!(creeper2.time_since_ignited, 0);
    }

    #[test]
    fn skeleton_fires_timed_arrows_within_15_blocks() {
        let mut world = TestWorld::flat(63);
        world.players.push(PlayerTarget::new(1, 10.0, 64.0, 0.0));

        let mut skel = ServerMob::new(250, MobType::Skeleton, 0.0, 64.0, 0.0);
        let mut shots = Vec::new();
        for tick in 0..120 {
            for ev in skel.tick(&world) {
                if matches!(ev, MobTickEvent::ShootArrow { target_id: 1, .. }) {
                    shots.push(tick);
                }
            }
        }
        assert!(shots.len() >= 2, "skeleton should fire multiple arrows in 120 ticks");
        let interval = shots[1] - shots[0];
        assert!(
            (20..=60).contains(&interval),
            "skeleton shot interval {} must be within 20..=60 ticks",
            interval
        );
    }

    #[test]
    fn spider_neutral_in_daylight_and_leaps_in_darkness() {
        let mut world = TestWorld::flat(63);
        world.daytime = true;
        world.sky_light = 15; // brightness 1.0 >= 0.5 -> neutral
        world.players.push(PlayerTarget::new(1, 3.0, 64.0, 0.0));

        let mut day_spider = ServerMob::new(300, MobType::Spider, 0.0, 64.0, 0.0);
        for _ in 0..10 {
            day_spider.tick(&world);
        }
        assert_eq!(
            day_spider.attack_target, None,
            "spider must remain neutral in bright daylight"
        );

        // At night (dark), spider acquires target and performs 0.4 Y-impulse leap at 2..=4 blocks.
        world.daytime = false;
        world.sky_light = 0;
        let mut night_spider = ServerMob::new(301, MobType::Spider, 0.0, 64.0, 0.0).with_seed(7);
        let mut leaped = false;
        for _ in 0..40 {
            // Keep player at 3.0 blocks ahead so leap range [2.0, 4.0] is maintained.
            world.players[0].x = night_spider.x + 3.0;
            for ev in night_spider.tick(&world) {
                if let MobTickEvent::Leap { vy, .. } = ev {
                    assert!((vy - 0.4).abs() < 1e-6);
                    leaped = true;
                }
            }
            if leaped {
                break;
            }
        }
        assert!(leaped, "spider should perform 0.4 Y-impulse leap attack in darkness");
    }

    #[test]
    fn enderman_stare_aggro_and_water_damage_teleport() {
        let mut world = TestWorld::flat(63);
        let mut player = PlayerTarget::new(1, 0.0, 64.0, 0.0);
        // Enderman at x = 10, eye/mid Y = 64 + 1.45 = 65.45; player eye at 65.62.
        let dir_x: f64 = 10.0;
        let dir_y: f64 = (64.0 + 2.9 * 0.5) - (64.0 + 1.62);
        let len = (dir_x * dir_x + dir_y * dir_y).sqrt();
        player.look_dir = [dir_x / len, dir_y / len, 0.0];
        world.players.push(player);

        let mut enderman = ServerMob::new(350, MobType::Enderman, 10.0, 64.0, 0.0).with_seed(99);
        assert!(enderman.is_player_staring(&world.players[0], &world));

        // Pumpkin prevents stare aggro.
        let mut pumpkin_player = world.players[0];
        pumpkin_player.wearing_pumpkin = true;
        assert!(!enderman.is_player_staring(&pumpkin_player, &world));

        let evs = enderman.tick(&world);
        assert!(evs
            .iter()
            .any(|e| matches!(e, MobTickEvent::EndermanStareAggro { target_id: 1, .. })));
        assert!(enderman.screaming);
        assert_eq!(enderman.attack_target, Some(1));

        // Projectile damage triggers safe random teleport dodge.
        let old_pos = [enderman.x, enderman.y, enderman.z];
        let dmg_evs = enderman.apply_damage(4.0, Some(1), true, &world);
        assert!(dmg_evs
            .iter()
            .any(|e| matches!(e, MobTickEvent::Teleport { .. })));
        assert_ne!([enderman.x, enderman.y, enderman.z], old_pos);
        assert_eq!(enderman.health, 40.0, "dodged arrow should deal 0 damage");

        // Standing in water deals 1.0 water damage and teleports away.
        let wx = enderman.x.floor() as i32;
        let wy = enderman.y.floor() as i32;
        let wz = enderman.z.floor() as i32;
        world.set_block(wx, wy, wz, PathBlockKind::Water);
        let water_evs = enderman.tick(&world);
        assert!(water_evs
            .iter()
            .any(|e| matches!(e, MobTickEvent::WaterDamage { damage, .. } if (*damage - 1.0).abs() < 1e-6)));
        assert!(water_evs
            .iter()
            .any(|e| matches!(e, MobTickEvent::Teleport { .. })));
    }

    #[test]
    fn passive_mob_tempt_and_panic_on_hit() {
        let mut world = TestWorld::flat(63);
        let mut player = PlayerTarget::new(1, 6.0, 64.0, 0.0);
        player.held_item_id = Some(ITEM_ID_WHEAT);
        world.players.push(player);

        let mut cow = ServerMob::new(400, MobType::Cow, 0.0, 64.0, 0.0).with_seed(12);
        let start_x = cow.x;
        for _ in 0..20 {
            cow.tick(&world);
        }
        assert!(
            cow.x > start_x + 1.0,
            "cow should walk toward player holding wheat within 10 blocks"
        );
        assert!(cow
            .tasks
            .has_active_goal(|g| matches!(g, AiGoalKind::Tempt { .. })));

        // Hitting the cow sets 100-tick revenge timer and preempts Tempt with 1.25x Panic!
        let _ = cow.apply_damage(2.0, Some(1), false, &world);
        assert_eq!(cow.revenge_ticks, 100);
        for _ in 0..4 {
            cow.tick(&world);
        }
        assert!(cow.is_panicking(), "hit passive mob must enter Panic state");
        assert!((cow.active_speed_mult - 1.25).abs() < 1e-6);

        // After 100 ticks without further damage, revenge timer expires.
        for _ in 0..100 {
            cow.tick(&world);
        }
        assert_eq!(cow.revenge_ticks, 0);
    }

    // --- 4. Spawner Rules Tests ---

    #[test]
    fn spawner_enforces_caps_distance_ring_light_grass_and_despawn() {
        let cfg = SpawnerConfig::default();
        assert_eq!(MobCategory::Hostile.vanilla_cap(), 70);
        assert_eq!(MobCategory::Creature.vanilla_cap(), 10);
        assert_eq!(MobCategory::Ambient.vanilla_cap(), 15);
        assert_eq!(MobCategory::Water.vanilla_cap(), 5);

        let mut world = TestWorld::flat(63);
        world.grass_surface = true;
        world.players.push(PlayerTarget::new(1, 0.0, 64.0, 0.0));

        // Dark night: hostile valid at distance 30 (in 24..=128) with count < 70.
        world.daytime = false;
        world.sky_light = 15; // night effective sky = 4 <= 7
        world.block_light = 0;
        assert!(can_spawn_mob_at(&world, MobCategory::Hostile, [30, 64, 0], 69, 289, &cfg));

        // Reject at exact cap 70.
        assert_eq!(
            check_spawn_mob_at(&world, MobCategory::Hostile, [30, 64, 0], 70, 289, &cfg),
            Err(SpawnRejectReason::CategoryCapReached)
        );

        // Reject too close (< 24 blocks) and too far (> 128 blocks).
        assert_eq!(
            check_spawn_mob_at(&world, MobCategory::Hostile, [20, 64, 0], 0, 289, &cfg),
            Err(SpawnRejectReason::TooCloseToPlayer)
        );
        assert_eq!(
            check_spawn_mob_at(&world, MobCategory::Hostile, [130, 64, 0], 0, 289, &cfg),
            Err(SpawnRejectReason::TooFarFromPlayer)
        );

        // Reject hostile when block light > 7.
        world.block_light = 8;
        assert_eq!(
            check_spawn_mob_at(&world, MobCategory::Hostile, [30, 64, 0], 0, 289, &cfg),
            Err(SpawnRejectReason::InvalidLightLevel)
        );

        // Passive creature requires light >= 9 AND grass surface AND cap < 10.
        world.daytime = true;
        world.sky_light = 15;
        world.block_light = 0;
        assert!(can_spawn_mob_at(&world, MobCategory::Creature, [30, 64, 0], 9, 289, &cfg));
        assert_eq!(
            check_spawn_mob_at(&world, MobCategory::Creature, [30, 64, 0], 10, 289, &cfg),
            Err(SpawnRejectReason::CategoryCapReached)
        );

        // Reject passive creature on non-grass.
        world.grass_surface = false;
        assert_eq!(
            check_spawn_mob_at(&world, MobCategory::Creature, [30, 64, 0], 0, 289, &cfg),
            Err(SpawnRejectReason::NotGrassForCreature)
        );

        // Reject spawning on bedrock.
        world.grass_surface = true;
        world.set_bedrock(35, 63, 0);
        assert_eq!(
            check_spawn_mob_at(&world, MobCategory::Creature, [35, 64, 0], 0, 289, &cfg),
            Err(SpawnRejectReason::InvalidSurface)
        );

        // Instant despawn > 128 blocks for hostiles, never for passives or Villager.
        assert_eq!(
            evaluate_despawn(MobType::Zombie, false, [129.0, 64.0, 0.0], 0, &world.players, &cfg, || 1),
            DespawnDecision::InstantDespawn
        );
        assert_eq!(
            evaluate_despawn(MobType::Cow, false, [200.0, 64.0, 0.0], 1000, &world.players, &cfg, || 0),
            DespawnDecision::Keep
        );
        assert_eq!(
            evaluate_despawn(MobType::Villager, false, [200.0, 64.0, 0.0], 1000, &world.players, &cfg, || 0),
            DespawnDecision::Keep
        );

        // Water mob requires water at feet and below, and non-solid above; cap = 5.
        world.set_block(40, 63, 0, PathBlockKind::Water);
        world.set_block(40, 64, 0, PathBlockKind::Water);
        assert!(can_spawn_mob_at(&world, MobCategory::Water, [40, 64, 0], 4, 289, &cfg));
        assert_eq!(
            check_spawn_mob_at(&world, MobCategory::Water, [40, 64, 0], 5, 289, &cfg),
            Err(SpawnRejectReason::CategoryCapReached)
        );
    }

    #[test]
    fn passive_species_tempt_items_wander_and_villager_behavior() {
        // Verify exact 1.8.9 mob IDs and tempt items for Pig, Sheep, Cow, Chicken, Villager.
        assert_eq!(MobType::from_mob_id(50), Some(MobType::Creeper));
        assert_eq!(MobType::from_mob_id(51), Some(MobType::Skeleton));
        assert_eq!(MobType::from_mob_id(52), Some(MobType::Spider));
        assert_eq!(MobType::from_mob_id(54), Some(MobType::Zombie));
        assert_eq!(MobType::from_mob_id(58), Some(MobType::Enderman));
        assert_eq!(MobType::from_mob_id(90), Some(MobType::Pig));
        assert_eq!(MobType::from_mob_id(91), Some(MobType::Sheep));
        assert_eq!(MobType::from_mob_id(92), Some(MobType::Cow));
        assert_eq!(MobType::from_mob_id(93), Some(MobType::Chicken));
        assert_eq!(MobType::from_mob_id(120), Some(MobType::Villager));

        assert!(MobType::Pig.tempt_items().contains(&ITEM_ID_CARROT));
        assert!(MobType::Sheep.tempt_items().contains(&ITEM_ID_WHEAT));
        assert!(MobType::Cow.tempt_items().contains(&ITEM_ID_WHEAT));
        assert!(MobType::Chicken.tempt_items().contains(&ITEM_ID_WHEAT_SEEDS));

        // Pig tempted by carrot, ignores wheat seeds.
        let mut world = TestWorld::flat(63);
        let mut player = PlayerTarget::new(1, 6.0, 64.0, 0.0);
        player.held_item_id = Some(ITEM_ID_WHEAT_SEEDS);
        world.players.push(player);

        let mut pig = ServerMob::new(500, MobType::Pig, 0.0, 64.0, 0.0).with_seed(5);
        for _ in 0..6 {
            pig.tick(&world);
        }
        assert!(!pig.tasks.has_active_goal(|g| matches!(g, AiGoalKind::Tempt { .. })));

        world.players[0].held_item_id = Some(ITEM_ID_CARROT);
        for _ in 0..12 {
            pig.tick(&world);
        }
        assert!(pig.tasks.has_active_goal(|g| matches!(g, AiGoalKind::Tempt { .. })));
        assert!(pig.x > 0.5, "pig should move toward carrot-holding player");

        // Villager wanders and watches nearby player within 8 blocks.
        let mut villager_world = TestWorld::flat(63);
        villager_world.players.push(PlayerTarget::new(2, 4.0, 64.0, 4.0));
        let mut villager = ServerMob::new(501, MobType::Villager, 0.0, 64.0, 0.0).with_seed(17);
        let mut saw_wander = false;
        let mut saw_watch = false;
        for _ in 0..600 {
            villager.tick(&villager_world);
            if villager.tasks.has_active_goal(|g| matches!(g, AiGoalKind::Wander { .. })) {
                saw_wander = true;
            }
            if villager.tasks.has_active_goal(|g| matches!(g, AiGoalKind::WatchClosest { .. })) {
                saw_watch = true;
            }
            if saw_wander && saw_watch {
                break;
            }
        }
        assert!(saw_wander, "villager should trigger random 1/120 wander");
        assert!(saw_watch, "villager should look at nearby player");
    }

    #[test]
    fn wave_1c_skeleton_stands_still_water_drag_order_uncapped_swim_and_empty_players_despawn() {
        // 1. Skeleton stands still (no 1.9+ strafing) once in range and seeTime >= 20
        let mut world = TestWorld::flat(63);
        world.players.push(PlayerTarget::new(1, 10.0, 64.0, 0.0));
        let mut skel = ServerMob::new(600, MobType::Skeleton, 0.0, 64.0, 0.0).with_seed(123);
        for _ in 0..45 {
            skel.tick(&world);
        }
        assert!(skel.arrow_see_ticks >= 20);
        assert!(skel.current_path.is_none());
        let pos_after_stop = [skel.x, skel.z];
        for _ in 0..25 {
            skel.tick(&world);
        }
        assert!(
            (skel.x - pos_after_stop[0]).abs() < 1e-6 && (skel.z - pos_after_stop[1]).abs() < 1e-6,
            "1.8.9 skeleton must stand still in range instead of strafing: before={pos_after_stop:?}, after=[{}, {}]",
            skel.x,
            skel.z
        );

        // 2. Water drag order: vy *= 0.8; vy -= 0.02 (EntityLivingBase.java:1224-1225)
        let mut water_world = TestWorld::flat(60);
        for y in 61..=70 {
            water_world.set_block(0, y, 0, PathBlockKind::Water);
        }
        let mut swimmer = ServerMob::new(601, MobType::Creeper, 0.5, 65.0, 0.5);
        swimmer.on_ground = false;
        swimmer.in_water = true;
        swimmer.vy = 0.5;
        swimmer.step_navigation_and_physics(&water_world);
        let expected_vy = 0.5 * 0.8 - 0.02;
        assert!(
            (swimmer.vy - expected_vy).abs() < 1e-12,
            "expected water drag vy = 0.5*0.8 - 0.02 = {expected_vy}, got {}",
            swimmer.vy
        );

        // 3. evaluate_despawn returns Keep when players slice is empty
        let cfg = SpawnerConfig::default();
        assert_eq!(
            evaluate_despawn(MobType::Zombie, false, [500.0, 64.0, 500.0], 1000, &[], &cfg, || 0),
            DespawnDecision::Keep
        );
    }

    #[test]
    fn pass24_walk_node_processor_rail_and_trapdoor_parity() {
        // 1. Exact vanilla `WalkNodeProcessor.java:184-188`: rails return -3 unless starting on a rail!
        let mut world = TestWorld::flat(63);
        for z in -2..=2 {
            world.set_block(2, 64, z, PathBlockKind::Rail);
        }
        let pf = PathFinder::for_mob(0.6, 1.95, 32.0);
        let detour = pf
            .find_path(&world, [0, 64, 0], [4, 64, 0], false, false)
            .expect("mob should detour around rail barrier");
        assert!(detour.reached_goal);
        assert!(
            detour.nodes.iter().all(|n| world.path_block_at(n.x, n.y, n.z) != PathBlockKind::Rail),
            "mob not starting on a rail must route around rails (WalkNodeProcessor.java:184-188)"
        );
        // When starting ON a rail, mob is allowed to walk off/across rails!
        let off_rail = pf
            .find_path(&world, [2, 64, 0], [4, 64, 0], false, false)
            .expect("mob starting on rail can exit");
        assert!(off_rail.reached_goal);

        // 2. Exact vanilla `BlockTrapDoor.isPassable` (`!OPEN`) + `WalkNodeProcessor.java:170-196`:
        // closed trapdoor (`open = false`) returns 2 (passable!), open trapdoor (`open = true`) returns -4 (not steppable over!).
        let mut td_world = TestWorld::flat(63);
        for z in -2..=2 {
            td_world.set_block(2, 64, z, PathBlockKind::Trapdoor { open: false });
        }
        let closed_path = pf
            .find_path(&td_world, [0, 64, 0], [4, 64, 0], false, false)
            .expect("mob walks through closed trapdoor node");
        assert!(closed_path.reached_goal);
        assert!(
            closed_path.nodes.iter().any(|n| n.x == 2 && n.z == 0),
            "closed trapdoor (open=false) must be passable (offset=2)"
        );

        let mut open_td_world = TestWorld::flat(63);
        for z in -2..=2 {
            open_td_world.set_block(2, 64, z, PathBlockKind::Trapdoor { open: true });
        }
        let open_path = pf
            .find_path(&open_td_world, [0, 64, 0], [4, 64, 0], false, false)
            .expect("mob should route around open trapdoor wall");
        assert!(open_path.reached_goal);
        assert!(
            open_path
                .nodes
                .iter()
                .all(|n| !matches!(open_td_world.path_block_at(n.x, n.y, n.z), PathBlockKind::Trapdoor { open: true })),
            "open trapdoor (open=true) must return -4 and not be stepped through"
        );
    }
}
