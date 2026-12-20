//! Minecraft 1.8.9 Hopper transfer simulator (`TileEntityHopper` + `BlockHopper`).
//!
//! Derived line-by-line from decompiled vanilla 1.8.9
//! `net.minecraft.tileentity.TileEntityHopper` and `net.minecraft.block.BlockHopper`:
//! - 5-slot hopper inventory (`HOPPER_SLOTS = 5`) with `transfer_cooldown` initialized to `-1`
//!   and reset to `8` (`HOPPER_TRANSFER_COOLDOWN`) after any push/pull transfer.
//! - Push-first then pull-second tick order (`update()` -> `updateHopper()`).
//! - Slot priority scan (`0..size`), exact `canCombine` stack merging, sided-inventory
//!   `ISidedInventory` filtering (`slots_for_face`, `can_insert_item`, `can_extract_item`),
//!   and hopper-to-hopper cooldown propagation (`mayTransfer()` when `transfer_cooldown <= 1`).

use valkyria_nbt::ItemStack;

/// Number of inventory slots inside a vanilla 1.8.9 Hopper (`TileEntityHopper.inventory.length`).
pub const HOPPER_SLOTS: usize = 5;
/// Vanilla 1.8.9 Hopper transfer cooldown in ticks (`TileEntityHopper.setTransferCooldown(8)`).
pub const HOPPER_TRANSFER_COOLDOWN: i32 = 8;

/// Vanilla 1.8.9 `EnumFacing` values used by `BlockHopper` and `ISidedInventory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum HopperFacing {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl HopperFacing {
    /// Decodes `BlockHopper.getFacing(int meta)` (`meta & 7`).
    #[inline]
    pub const fn from_block_meta(meta: u8) -> Self {
        match meta & 7 {
            0 => Self::Down,
            1 => Self::Up,
            2 => Self::North,
            3 => Self::South,
            4 => Self::West,
            5 => Self::East,
            _ => Self::Down,
        }
    }

    /// Decodes `BlockHopper.isEnabled(int meta)` (`(meta & 8) != 8`).
    #[inline]
    pub const fn is_enabled_from_meta(meta: u8) -> bool {
        (meta & 8) != 8
    }

    /// Exact `EnumFacing.getOpposite()`.
    #[inline]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }

    /// Exact `(frontOffsetX, frontOffsetY, frontOffsetZ)` for neighbor block lookup.
    #[inline]
    pub const fn offset(self) -> (i32, i32, i32) {
        match self {
            Self::Down => (0, -1, 0),
            Self::Up => (0, 1, 0),
            Self::North => (0, 0, -1),
            Self::South => (0, 0, 1),
            Self::West => (-1, 0, 0),
            Self::East => (1, 0, 0),
        }
    }
}

/// Vanilla 1.8.9 `IInventory` + optional `ISidedInventory` trait for Hopper transfers.
pub trait HopperInventory {
    /// Number of slots (`IInventory.getSizeInventory`).
    fn size_inventory(&self) -> usize;

    /// Read-only view of slot `slot` (`IInventory.getStackInSlot`).
    fn get_stack(&self, slot: usize) -> Option<&ItemStack>;

    /// Mutable view of slot `slot`.
    fn get_stack_mut(&mut self, slot: usize) -> Option<&mut ItemStack>;

    /// Replaces slot `slot` (`IInventory.setInventorySlotContents`), clamping to
    /// [`Self::inventory_stack_limit`] when non-empty.
    fn set_stack(&mut self, slot: usize, stack: Option<ItemStack>);

    /// Maximum stack size accepted by this inventory (`IInventory.getInventoryStackLimit`, default `64`).
    fn inventory_stack_limit(&self) -> u8 {
        64
    }

    /// `IInventory.isItemValidForSlot(slot, stack)` (default `true`).
    fn is_item_valid_for_slot(&self, _slot: usize, _stack: &ItemStack) -> bool {
        true
    }

    /// Optional `ISidedInventory.getSlotsForFace(side)`. Returning `None` treats the
    /// inventory as a regular non-sided `IInventory` (e.g., Chest, Hopper, Dispenser).
    fn slots_for_face(&self, _side: HopperFacing) -> Option<Vec<usize>> {
        None
    }

    /// `ISidedInventory.canInsertItem(slot, stack, side)` (only consulted when
    /// `slots_for_face` returns `Some(_)` and `side` is `Some(_)`).
    fn can_insert_item(&self, _slot: usize, _stack: &ItemStack, _side: HopperFacing) -> bool {
        true
    }

    /// `ISidedInventory.canExtractItem(slot, stack, side)` (only consulted when
    /// `slots_for_face` returns `Some(_)`).
    fn can_extract_item(&self, _slot: usize, _stack: &ItemStack, _side: HopperFacing) -> bool {
        true
    }

    /// Hook invoked by [`insert_stack`] after a stack is inserted into this inventory.
    ///
    /// `TileEntityHopper` overrides this to apply vanilla hopper-chain cooldown propagation
    /// (`if (target.mayTransfer()) target.setTransferCooldown(8)`).
    fn on_hopper_inserted(&mut self) {}

    /// Exact `TileEntityHopper.decrStackSize(int slot, int count)`.
    fn decr_stack_size(&mut self, slot: usize, count: u8) -> Option<ItemStack> {
        let existing = self.get_stack(slot)?.clone();
        if existing.count <= count {
            self.set_stack(slot, None);
            Some(existing)
        } else {
            let mut taken = existing.clone();
            taken.count = count;
            let mut remainder = existing;
            remainder.count -= count;
            if remainder.count == 0 {
                self.set_stack(slot, None);
            } else {
                self.set_stack(slot, Some(remainder));
            }
            Some(taken)
        }
    }
}

/// Generic non-sided container inventory (`TileEntityChest`, `TileEntityDispenser`, etc.).
#[derive(Debug, Clone, PartialEq)]
pub struct SimpleInventory {
    pub slots: Vec<Option<ItemStack>>,
    pub stack_limit: u8,
}

impl SimpleInventory {
    /// Creates an empty inventory with `size` slots and stack limit `64`.
    pub fn new(size: usize) -> Self {
        Self {
            slots: vec![None; size],
            stack_limit: 64,
        }
    }

    /// Creates a standard 27-slot single Chest inventory (`TileEntityChest`).
    pub fn chest() -> Self {
        Self::new(27)
    }

    /// Creates a standard 54-slot double Chest inventory (`InventoryLargeChest`).
    pub fn double_chest() -> Self {
        Self::new(54)
    }
}

impl HopperInventory for SimpleInventory {
    fn size_inventory(&self) -> usize {
        self.slots.len()
    }

    fn get_stack(&self, slot: usize) -> Option<&ItemStack> {
        self.slots.get(slot).and_then(|s| s.as_ref())
    }

    fn get_stack_mut(&mut self, slot: usize) -> Option<&mut ItemStack> {
        self.slots.get_mut(slot).and_then(|s| s.as_mut())
    }

    fn set_stack(&mut self, slot: usize, mut stack: Option<ItemStack>) {
        if let Some(dst) = self.slots.get_mut(slot) {
            if let Some(ref mut s) = stack {
                if s.count == 0 {
                    *dst = None;
                    return;
                }
                if s.count > self.stack_limit {
                    s.count = self.stack_limit;
                }
            }
            *dst = stack;
        }
    }

    fn inventory_stack_limit(&self) -> u8 {
        self.stack_limit
    }
}

/// Exact `TileEntityHopper.canCombine(ItemStack a, ItemStack b)` (`TileEntityHopper.java:476-484`).
#[inline]
pub fn hopper_can_combine(existing: &ItemStack, incoming: &ItemStack) -> bool {
    if existing.item_id != incoming.item_id {
        return false;
    }
    if existing.damage != incoming.damage {
        return false;
    }
    if existing.count > existing.max_stack_size() {
        return false;
    }
    existing.nbt == incoming.nbt
}

/// Exact `TileEntityHopper.isInventoryFull(IInventory inv, EnumFacing side)`.
pub fn is_inventory_full(inv: &dyn HopperInventory, side: HopperFacing) -> bool {
    if let Some(slots) = inv.slots_for_face(side) {
        for slot in slots {
            match inv.get_stack(slot) {
                None => return false,
                Some(s) if s.count != s.max_stack_size() => return false,
                _ => {}
            }
        }
    } else {
        for slot in 0..inv.size_inventory() {
            match inv.get_stack(slot) {
                None => return false,
                Some(s) if s.count != s.max_stack_size() => return false,
                _ => {}
            }
        }
    }
    true
}

/// Exact `TileEntityHopper.isInventoryEmpty(IInventory inv, EnumFacing side)`.
pub fn is_inventory_empty(inv: &dyn HopperInventory, side: HopperFacing) -> bool {
    if let Some(slots) = inv.slots_for_face(side) {
        for slot in slots {
            if inv.get_stack(slot).is_some() {
                return false;
            }
        }
    } else {
        for slot in 0..inv.size_inventory() {
            if inv.get_stack(slot).is_some() {
                return false;
            }
        }
    }
    true
}

/// Exact `TileEntityHopper.canInsertItemInSlot(IInventory inv, ItemStack stack, int slot, EnumFacing side)`.
fn can_insert_item_in_slot(
    inv: &dyn HopperInventory,
    stack: &ItemStack,
    slot: usize,
    side: Option<HopperFacing>,
    is_sided: bool,
) -> bool {
    if !inv.is_item_valid_for_slot(slot, stack) {
        return false;
    }
    if is_sided
        && let Some(face) = side
    {
        return inv.can_insert_item(slot, stack, face);
    }
    true
}

/// Exact `TileEntityHopper.insertStack(IInventory inv, ItemStack stack, int slot, EnumFacing side)`.
fn insert_stack(
    inv: &mut dyn HopperInventory,
    mut stack: ItemStack,
    slot: usize,
    side: Option<HopperFacing>,
    is_sided: bool,
) -> Option<ItemStack> {
    if can_insert_item_in_slot(inv, &stack, slot, side, is_sided) {
        let mut modified = false;
        let existing_empty = inv.get_stack(slot).is_none();
        if existing_empty {
            inv.set_stack(slot, Some(stack));
            modified = true;
            if modified {
                inv.on_hopper_inserted();
            }
            return None;
        } else if let Some(existing) = inv.get_stack_mut(slot)
            && hopper_can_combine(existing, &stack)
        {
            let max_stack = stack.max_stack_size();
            let room = max_stack.saturating_sub(existing.count);
            let moved = stack.count.min(room);
            stack.count -= moved;
            existing.count += moved;
            modified = moved > 0;
        }
        if modified {
            inv.on_hopper_inserted();
        }
    }
    if stack.count == 0 { None } else { Some(stack) }
}

/// Exact `TileEntityHopper.putStackInInventoryAllSlots(IInventory inv, ItemStack stack, EnumFacing side)`.
///
/// Attempts to insert `stack` across `inv`'s slots in priority order (`0..size` or
/// `slots_for_face(side)` when sided and `side.is_some()`), merging with matching stacks
/// or occupying empty slots. Returns any leftover stack, or `None` if fully inserted.
pub fn put_stack_in_inventory_all_slots(
    inv: &mut dyn HopperInventory,
    stack: ItemStack,
    side: Option<HopperFacing>,
) -> Option<ItemStack> {
    if stack.count == 0 {
        return None;
    }
    let mut current = Some(stack);
    if let Some(face) = side
        && let Some(slots) = inv.slots_for_face(face)
    {
        for slot in slots {
            let Some(st) = current.take() else {
                break;
            };
            if st.count == 0 {
                break;
            }
            current = insert_stack(inv, st, slot, Some(face), true);
        }
    } else {
        let size = inv.size_inventory();
        for slot in 0..size {
            let Some(st) = current.take() else {
                break;
            };
            if st.count == 0 {
                break;
            }
            current = insert_stack(inv, st, slot, side, false);
        }
    }

    match current {
        Some(ref s) if s.count == 0 => None,
        other => other,
    }
}

/// Exact vanilla 1.8.9 `TileEntityHopper` state machine.
#[derive(Debug, Clone, PartialEq)]
pub struct HopperState {
    pub slots: [Option<ItemStack>; HOPPER_SLOTS],
    pub facing: HopperFacing,
    /// `BlockHopper.isEnabled(meta)` (`false` when locked by Redstone power, bit `0x8`).
    pub enabled: bool,
    /// Exact `TileEntityHopper.transferCooldown` (initialized to `-1` in vanilla!).
    pub transfer_cooldown: i32,
}

impl HopperState {
    /// Creates a new enabled Hopper facing `facing` with `transfer_cooldown = -1`.
    pub fn new(facing: HopperFacing) -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            facing,
            enabled: true,
            transfer_cooldown: -1,
        }
    }

    /// Creates a new Hopper decoded from block metadata (`meta & 7` = facing, `(meta & 8) == 0` = enabled).
    pub fn from_block_meta(meta: u8) -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            facing: HopperFacing::from_block_meta(meta),
            enabled: HopperFacing::is_enabled_from_meta(meta),
            transfer_cooldown: -1,
        }
    }

    /// Exact `TileEntityHopper.isOnTransferCooldown()` (`transferCooldown > 0`).
    #[inline]
    pub const fn is_on_transfer_cooldown(&self) -> bool {
        self.transfer_cooldown > 0
    }

    /// Exact `TileEntityHopper.mayTransfer()` (`transferCooldown <= 1`).
    #[inline]
    pub const fn may_transfer(&self) -> bool {
        self.transfer_cooldown <= 1
    }

    /// Exact `TileEntityHopper.setTransferCooldown(int)`.
    #[inline]
    pub fn set_transfer_cooldown(&mut self, ticks: i32) {
        self.transfer_cooldown = ticks;
    }

    /// Exact `TileEntityHopper.isEmpty()`.
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(|s| s.is_none())
    }

    /// Exact `TileEntityHopper.isFull()`.
    pub fn is_full(&self) -> bool {
        self.slots.iter().all(|s| match s {
            None => false,
            Some(st) => st.count == st.max_stack_size(),
        })
    }

    /// Exact `TileEntityHopper.transferItemsOut()` pushing 1 item from the lowest non-empty
    /// hopper slot into `target` through face `self.facing.opposite()`.
    pub fn transfer_items_out(&mut self, target: &mut dyn HopperInventory) -> bool {
        let side = self.facing.opposite();
        if is_inventory_full(target, side) {
            return false;
        }
        for slot in 0..HOPPER_SLOTS {
            if let Some(original) = self.slots[slot].clone() {
                if let Some(one) = self.decr_stack_size(slot, 1) {
                    let rem = put_stack_in_inventory_all_slots(target, one, Some(side));
                    if rem.is_none() {
                        return true;
                    }
                }
                self.set_stack(slot, Some(original));
            }
        }
        false
    }

    /// Exact `TileEntityHopper.captureDroppedItems` inventory-above pull branch,
    /// pulling 1 item from `source`'s `EnumFacing.DOWN` side into this hopper.
    pub fn pull_items_from(&mut self, source: &mut dyn HopperInventory) -> bool {
        let side = HopperFacing::Down;
        if is_inventory_empty(source, side) {
            return false;
        }
        let sided_slots = source.slots_for_face(side);
        let is_sided = sided_slots.is_some();
        let slots: Vec<usize> = sided_slots.unwrap_or_else(|| (0..source.size_inventory()).collect());

        for slot in slots {
            let Some(original) = source.get_stack(slot).cloned() else {
                continue;
            };
            if is_sided && !source.can_extract_item(slot, &original, side) {
                continue;
            }
            if let Some(one) = source.decr_stack_size(slot, 1) {
                let rem = put_stack_in_inventory_all_slots(self, one, None);
                if rem.is_none() {
                    return true;
                }
            }
            source.set_stack(slot, Some(original));
        }
        false
    }

    /// Exact `TileEntityHopper.putDropInInventoryAllSlots(hopper, entityItem)` for capturing
    /// a dropped item stack above the hopper when no container sits above it.
    pub fn capture_dropped_item(&mut self, dropped: &mut Option<ItemStack>) -> bool {
        let Some(stack) = dropped.clone() else {
            return false;
        };
        let rem = put_stack_in_inventory_all_slots(self, stack, None);
        if rem.is_none() {
            *dropped = None;
            true
        } else {
            *dropped = rem;
            false
        }
    }

    /// Exact `TileEntityHopper.updateHopper()` (`TileEntityHopper.java:175-198`):
    /// attempts push (`transfer_items_out`) then pull (`pull_items_from`), setting
    /// `transfer_cooldown = 8` if either succeeds.
    pub fn update_hopper(
        &mut self,
        above: Option<&mut dyn HopperInventory>,
        target: Option<&mut dyn HopperInventory>,
    ) -> bool {
        if !self.is_on_transfer_cooldown() && self.enabled {
            let mut transferred = false;
            if !self.is_empty()
                && let Some(dst) = target
            {
                transferred = self.transfer_items_out(dst);
            }
            if !self.is_full()
                && let Some(src) = above
            {
                transferred = self.pull_items_from(src) || transferred;
            }
            if transferred {
                self.set_transfer_cooldown(HOPPER_TRANSFER_COOLDOWN);
                return true;
            }
        }
        false
    }

    /// Advances the Hopper by one vanilla 1.8.9 server tick (`TileEntityHopper.update()`).
    ///
    /// Returns `true` if an item was pushed or pulled on this tick.
    pub fn tick(
        &mut self,
        above: Option<&mut dyn HopperInventory>,
        target: Option<&mut dyn HopperInventory>,
    ) -> bool {
        self.transfer_cooldown -= 1;
        if !self.is_on_transfer_cooldown() {
            self.set_transfer_cooldown(0);
            return self.update_hopper(above, target);
        }
        false
    }
}

impl HopperInventory for HopperState {
    fn size_inventory(&self) -> usize {
        HOPPER_SLOTS
    }

    fn get_stack(&self, slot: usize) -> Option<&ItemStack> {
        self.slots.get(slot).and_then(|s| s.as_ref())
    }

    fn get_stack_mut(&mut self, slot: usize) -> Option<&mut ItemStack> {
        self.slots.get_mut(slot).and_then(|s| s.as_mut())
    }

    fn set_stack(&mut self, slot: usize, mut stack: Option<ItemStack>) {
        if let Some(dst) = self.slots.get_mut(slot) {
            if let Some(ref mut s) = stack {
                if s.count == 0 {
                    *dst = None;
                    return;
                }
                if s.count > 64 {
                    s.count = 64;
                }
            }
            *dst = stack;
        }
    }

    fn on_hopper_inserted(&mut self) {
        if self.may_transfer() {
            self.set_transfer_cooldown(HOPPER_TRANSFER_COOLDOWN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hopper_to_chest_24_ticks_transfers_exact_3_items_from_slot_0_first() {
        let mut hopper = HopperState::from_block_meta(5); // East, enabled
        assert_eq!(hopper.facing, HopperFacing::East);
        assert!(hopper.enabled);
        assert_eq!(hopper.transfer_cooldown, -1);

        hopper.set_stack(0, Some(ItemStack::new(1, 5, 0))); // 5 stone
        hopper.set_stack(1, Some(ItemStack::new(4, 3, 0))); // 3 cobblestone
        let mut chest = SimpleInventory::chest();

        let mut transfer_ticks = Vec::new();
        for t in 0..24 {
            if hopper.tick(None, Some(&mut chest)) {
                transfer_ticks.push(t);
            }
        }
        assert_eq!(transfer_ticks, vec![0, 8, 16]);
        assert_eq!(hopper.get_stack(0), Some(&ItemStack::new(1, 2, 0)));
        assert_eq!(hopper.get_stack(1), Some(&ItemStack::new(4, 3, 0)));
        assert_eq!(chest.get_stack(0), Some(&ItemStack::new(1, 3, 0)));
        assert_eq!(chest.get_stack(1), None);
    }

    #[test]
    fn hopper_pull_then_push_merges_stacks_and_respects_redstone_lock() {
        let mut above = SimpleInventory::chest();
        above.set_stack(0, Some(ItemStack::new(264, 2, 0))); // 2 diamonds
        let mut hopper = HopperState::new(HopperFacing::Down);
        let mut below = SimpleInventory::chest();

        // Tick 0: hopper empty -> pulls 1 diamond from above, sets cooldown=8
        assert!(hopper.tick(Some(&mut above), Some(&mut below)));
        assert_eq!(above.get_stack(0), Some(&ItemStack::new(264, 1, 0)));
        assert_eq!(hopper.get_stack(0), Some(&ItemStack::new(264, 1, 0)));
        assert_eq!(below.get_stack(0), None);

        // Lock hopper with redstone during cooldown -> tick 8 must NOT transfer
        hopper.enabled = false;
        for _ in 1..=8 {
            assert!(!hopper.tick(Some(&mut above), Some(&mut below)));
        }
        assert_eq!(below.get_stack(0), None);

        // Unlock -> immediately pushes 1 diamond into below AND pulls 2nd diamond from above on same tick!
        hopper.enabled = true;
        assert!(hopper.tick(Some(&mut above), Some(&mut below)));
        assert_eq!(above.get_stack(0), None);
        assert_eq!(hopper.get_stack(0), Some(&ItemStack::new(264, 1, 0)));
        assert_eq!(below.get_stack(0), Some(&ItemStack::new(264, 1, 0)));
    }

    #[test]
    fn hopper_chain_propagates_8_tick_cooldown_via_may_transfer() {
        let mut h1 = HopperState::new(HopperFacing::East);
        h1.set_stack(0, Some(ItemStack::new(1, 2, 0)));
        let mut h2 = HopperState::new(HopperFacing::East);
        assert!(h2.may_transfer());

        // h1 pushes into h2 -> h2 receives cooldown = 8 via on_hopper_inserted()
        assert!(h1.tick(None, Some(&mut h2)));
        assert_eq!(h1.transfer_cooldown, 8);
        assert_eq!(h2.transfer_cooldown, 8);
        assert_eq!(h2.get_stack(0), Some(&ItemStack::new(1, 1, 0)));
    }
}
