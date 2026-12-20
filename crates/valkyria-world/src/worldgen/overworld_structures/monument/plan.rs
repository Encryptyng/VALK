//! The monument starts with two floors of 5×4 cells and a third of 3×2.
//! Carve passages in shuffled order while keeping each cell reachable from
//! the entry. Room dimensions are chosen only after the graph is complete.
use super::{Box3, MapSeed, WorldGenRng, world_box, world_pos};

pub(super) const DOWN: usize = 0;
pub(super) const UP: usize = 1;
pub(super) const NORTH: usize = 2;
pub(super) const SOUTH: usize = 3;
pub(super) const WEST: usize = 4;
pub(super) const EAST: usize = 5;
const ENTRY: usize = 2;
const ROOF: usize = 75;
const LEFT: usize = 76;
const RIGHT: usize = 77;

#[derive(Clone, Copy, Default)]
pub(super) struct Cell {
    neighbors: [Option<usize>; 6],
    pub(super) open: [bool; 6],
    claimed: bool,
}

impl Cell {
    pub(super) fn roof(&self) -> bool {
        self.neighbors[UP].is_none()
    }
}

type Grid = [Cell; 78];

fn connect(grid: &mut Grid, from: usize, dir: usize, to: usize) {
    grid[from].neighbors[dir] = Some(to);
    grid[to].neighbors[dir ^ 1] = Some(from);
}

fn connected(grid: &Grid, start: usize) -> bool {
    let mut visited = [false; 78];
    let mut pending = [0; 78];
    pending[0] = start;
    visited[start] = true;
    let mut len = 1;
    while len > 0 {
        len -= 1;
        let cell = pending[len];
        if cell == ENTRY {
            return true;
        }
        for (dir, &next) in grid[cell].neighbors.iter().enumerate() {
            if let Some(i) = next
                && grid[cell].open[dir]
                && !visited[i]
            {
                visited[i] = true;
                pending[len] = i;
                len += 1;
            }
        }
    }
    false
}

fn build_grid(rng: &mut WorldGenRng) -> (Grid, Vec<usize>, usize) {
    let mut grid = [Cell::default(); 78];
    let mut order = Vec::with_capacity(46);
    for y in 0..3 {
        for z in 0..if y == 2 { 2 } else { 4 } {
            let (left, right) = if y == 2 { (1, 3) } else { (0, 4) };
            for x in left..=right {
                let i = y * 25 + z * 5 + x;
                order.push(i);
                if x > left {
                    connect(&mut grid, i, WEST, i - 1);
                }
                if z > 0 {
                    connect(&mut grid, i, SOUTH, i - 5);
                }
                if y > 0 {
                    connect(&mut grid, i, DOWN, i - 25);
                }
            }
        }
    }
    connect(&mut grid, 52, UP, ROOF);
    connect(&mut grid, 25, SOUTH, LEFT);
    connect(&mut grid, 29, SOUTH, RIGHT);
    for i in [ROOF, LEFT, RIGHT, ENTRY] {
        grid[i].claimed = true;
    }
    let core = 10 + rng.next_int(4) as usize;
    for offset in [0, 1, 5, 6, 25, 26, 30, 31] {
        grid[core + offset].claimed = true;
    }
    // Only the roof connector is initialized along with the ordinary cells.
    for cell in &mut grid[..=ROOF] {
        cell.open = cell.neighbors.map(|link| link.is_some());
    }
    for i in (1..order.len()).rev() {
        order.swap(i, rng.next_int((i + 1) as i32) as usize);
    }
    for &i in &order {
        let mut removed = 0;
        for _ in 0..5 {
            let dir = rng.next_int(6) as usize;
            if !grid[i].open[dir] {
                continue;
            }
            let next = grid[i].neighbors[dir].unwrap();
            grid[i].open[dir] = false;
            grid[next].open[dir ^ 1] = false;
            if connected(&grid, i) && connected(&grid, next) {
                removed += 1;
                if removed == 2 {
                    break;
                }
            } else {
                grid[i].open[dir] = true;
                grid[next].open[dir ^ 1] = true;
            }
        }
    }
    (grid, order, core)
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Entry,
    Core,
    DoubleXY,
    DoubleYZ,
    DoubleZ,
    DoubleX,
    DoubleY,
    Sponge,
    Simple(i32),
    Wing(bool),
    Penthouse,
}

#[derive(Clone, Copy)]
pub(super) struct Room {
    pub(super) kind: Kind,
    pub(super) index: usize,
    pub(super) bounds: Box3,
}

impl Room {
    fn fits(grid: &mut Grid, i: usize, rng: &mut WorldGenRng) -> Kind {
        use Kind::*;
        grid[i].claimed = true;
        let free = |id: usize, d: usize| {
            let cell = &grid[id];
            cell.open[d] && cell.neighbors[d].is_some_and(|j| !grid[j].claimed)
        };
        let east = free(i, EAST);
        let north = free(i, NORTH);
        let up = free(i, UP);
        if east && up && free(i + 1, UP) {
            for j in [i + 1, i + 25, i + 26] {
                grid[j].claimed = true;
            }
            DoubleXY
        } else if north && up && free(i + 5, UP) {
            for j in [i + 5, i + 25, i + 30] {
                grid[j].claimed = true;
            }
            DoubleYZ
        } else if north {
            grid[i + 5].claimed = true;
            DoubleZ
        } else if east {
            grid[i + 1].claimed = true;
            DoubleX
        } else if up {
            grid[i + 25].claimed = true;
            DoubleY
        } else if !grid[i].open[UP..].iter().any(|&v| v) {
            Sponge
        } else {
            Simple(rng.next_int(3))
        }
    }

    fn from_grid(b: Box3, dir: u8, i: usize, kind: Kind) -> Self {
        use Kind::*;
        let (w, h, d) = match kind {
            Core => (16, 8, 16),
            DoubleXY => (16, 8, 8),
            DoubleYZ => (8, 8, 16),
            DoubleZ => (8, 4, 16),
            DoubleX => (16, 4, 8),
            DoubleY => (8, 8, 8),
            _ => (8, 4, 8),
        };
        let (x, y, z) = (
            9 + (i % 5) as i32 * 8,
            (i / 25) as i32 * 4,
            22 + (i / 5 % 5) as i32 * 8,
        );
        Self {
            kind,
            index: i,
            bounds: world_box(b, dir, [x, y, z, x + w - 1, y + h - 1, z + d - 1]),
        }
    }
}

pub(in crate::worldgen::overworld_structures) struct Monument {
    pub(in crate::worldgen::overworld_structures) bounds: Box3,
    pub(in crate::worldgen::overworld_structures) dir: u8,
    pub(super) grid: Grid,
    pub(super) rooms: Vec<Room>,
}

impl Monument {
    pub(in crate::worldgen::overworld_structures) fn new(seed: i64, cx: i32, cz: i32) -> Self {
        let mut rng = MapSeed::new(seed).at(cx, cz);
        let dir = rng.next_int(4) as u8;
        let (x, z) = (cx * 16 + 8 - 29, cz * 16 + 8 - 29);
        let b = Box3::new(x, 39, z, x + 57, 61, z + 57);
        let (mut grid, order, core) = build_grid(&mut rng);
        let mut rooms = vec![
            Room::from_grid(b, dir, ENTRY, Kind::Entry),
            Room::from_grid(b, dir, core, Kind::Core),
        ];
        for i in order {
            if grid[i].claimed {
                continue;
            }
            let kind = Room::fits(&mut grid, i, &mut rng);
            rooms.push(Room::from_grid(b, dir, i, kind));
        }
        let side = rng.next_i32() & 1 == 1;
        for (x, variant) in [(1, side), (34, !side)] {
            rooms.push(Room {
                kind: Kind::Wing(variant),
                index: 0,
                bounds: world_box(b, dir, [x, 1, 1, x + 22, 8, 21]),
            });
        }
        rooms.push(Room {
            kind: Kind::Penthouse,
            index: 0,
            bounds: world_box(b, dir, [22, 13, 22, 35, 17, 35]),
        });
        Self {
            bounds: b,
            dir,
            grid,
            rooms,
        }
    }

    pub(in crate::worldgen::overworld_structures) fn elders(
        &self,
    ) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.rooms.iter().filter_map(|room| {
            let (x, y, z) = match room.kind {
                Kind::Wing(false) => (11, 2, 16),
                Kind::Wing(true) => (11, 5, 13),
                Kind::Penthouse => (6, 1, 6),
                _ => return None,
            };
            Some(world_pos(room.bounds, self.dir, x, y, z))
        })
    }
}
