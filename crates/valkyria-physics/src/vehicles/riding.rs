//! Mounted input packets, horse jump charging and state transitions.

/// `EntityLivingBase.onLivingUpdate()` travel multiplier applied to `moveStrafing`
/// before `EntityPlayerSP.onUpdate()` emits `C0CPacketInput` (`0.98F`).
pub const C0C_STRAFE_SCALE: f32 = 0.98;
/// `EntityLivingBase.onLivingUpdate()` travel multiplier applied to `moveForward`
/// before `EntityPlayerSP.onUpdate()` emits `C0CPacketInput` (`0.98F`).
pub const C0C_FORWARD_SCALE: f32 = 0.98;
/// `MovementInputFromOptions.updatePlayerMoveState()` sneak scale (`0.3` in `f64`).
pub const C0C_SNEAK_SCALE: f64 = 0.3;
/// `C0CPacketInput` wire flag bit 0: jumping (`0x01`).
pub const C0C_FLAG_JUMP: u8 = 0x01;
/// `C0CPacketInput` wire flag bit 1: sneaking / unmount (`0x02`).
pub const C0C_FLAG_UNMOUNT: u8 = 0x02;

/// Vanilla 1.8.9 (Protocol 47) `C0BPacketEntityAction.Action.RIDING_JUMP.ordinal()`.
///
/// Verified directly from decompiled `C0BPacketEntityAction.java` + `PacketBuffer.writeEnumValue`:
/// - `0` = `START_SNEAKING`
/// - `1` = `STOP_SNEAKING`
/// - `2` = `STOP_SLEEPING`
/// - `3` = `START_SPRINTING`
/// - `4` = `STOP_SPRINTING`
/// - `5` = `RIDING_JUMP`
/// - `6` = `OPEN_INVENTORY`
pub const C0B_ACTION_RIDING_JUMP: i32 = 5;

/// Vanilla 1.8.9 (Protocol 47) `C0BPacketEntityAction.Action.OPEN_INVENTORY.ordinal()`.
pub const C0B_ACTION_OPEN_INVENTORY: i32 = 6;

/// `EntityHorse` DataWatcher index 16 bitmask for `isHorseSaddled()` (`bit 2 = 4`).
pub const HORSE_FLAG_SADDLED: i32 = 4;
/// `GuiIngame.renderHorseJumpBar` bar texture width in GUI pixels (`182`).
pub const HORSE_JUMP_BAR_WIDTH: i32 = 182;
/// Kind of entity the local player is mounted on (via `S1BPacketEntityAttach`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleKind {
    Boat,
    Minecart,
    /// `EntityHorse` (including donkey/mule/zombie/skeleton horse) with saddle flag.
    Horse {
        saddled: bool,
    },
    Pig,
    Other,
}

impl VehicleKind {
    /// Decodes `EntityHorse.isHorseSaddled()` from DataWatcher index `16` integer flags.
    #[inline]
    pub const fn horse_from_metadata_flags(flags: i32) -> Self {
        Self::Horse {
            saddled: (flags & HORSE_FLAG_SADDLED) != 0,
        }
    }
}

/// Per-tick raw keyboard controls while mounted (`MovementInputFromOptions`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RidingInput {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub sneak: bool,
}

/// Exact 1.8.9 `C0CPacketInput` (`SteerVehicle`, packet ID `0x0C`) payload.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteerVehiclePacket {
    /// Sideways input (`±0.98`, or `±0.294` when sneaking, `0.0` when neutral).
    pub strafe: f32,
    /// Forward input (`±0.98`, or `±0.294` when sneaking, `0.0` when neutral).
    pub forward: f32,
    /// Spacebar state (`bit 0` in wire flags byte).
    pub jump: bool,
    /// Sneak / dismount state (`bit 1` in wire flags byte).
    pub unmount: bool,
}

impl SteerVehiclePacket {
    /// Wire flags byte written by `C0CPacketInput.writePacketData`.
    #[inline]
    pub const fn flags_byte(&self) -> u8 {
        let mut flags = 0u8;
        if self.jump {
            flags |= C0C_FLAG_JUMP;
        }
        if self.unmount {
            flags |= C0C_FLAG_UNMOUNT;
        }
        flags
    }
}

/// Exact 1.8.9 `C0BPacketEntityAction` (packet ID `0x0B`) payload emitted for riding actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityActionPacket {
    pub entity_id: i32,
    /// Protocol 47 `C0BPacketEntityAction.Action` ordinal (`5 = RIDING_JUMP`, `6 = OPEN_INVENTORY`).
    pub action_id: i32,
    /// Auxiliary data (`0..=100` for `RIDING_JUMP`, `0` for `OPEN_INVENTORY`).
    pub action_param: i32,
}

/// Exact 1.8.9 `C05PacketPlayerLook` emitted ahead of `C0CPacketInput` while riding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RidingLookPacket {
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}

/// Outbound packets generated during a single riding tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RidingTickOutput {
    /// Emitted on Space release while riding a saddled horse (`EntityPlayerSP.sendHorseJump`).
    pub horse_jump: Option<EntityActionPacket>,
    /// `C05PacketPlayerLook` emitted every tick while mounted (`EntityPlayerSP.onUpdate`).
    pub look: Option<RidingLookPacket>,
    /// `C0CPacketInput` emitted every tick while mounted (`EntityPlayerSP.onUpdate`).
    pub steer: Option<SteerVehiclePacket>,
}

/// Exact 1.8.9 client-side riding input controller and horse jump charge state machine.
///
/// Matches `EntityPlayerSP.onLivingUpdate()` (lines 542-551, 613-637),
/// `EntityLivingBase.onLivingUpdate()` (lines 1463-1464), and
/// `EntityPlayerSP.onUpdate()` (lines 109-112).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RidingController {
    pub local_player_id: i32,
    pub vehicle_id: Option<i32>,
    pub vehicle_kind: Option<VehicleKind>,
    /// Exact `EntityPlayerSP.horseJumpPowerCounter`.
    pub horse_jump_power_counter: i32,
    /// Exact `EntityPlayerSP.horseJumpPower` (`0.0..=1.0`).
    pub horse_jump_power: f32,
    /// Previous tick's `movementInput.jump` (`var1` in `EntityPlayerSP.onLivingUpdate`).
    pub prev_jump: bool,
    /// Most recent post-`0.98F` `EntityLivingBase.moveStrafing`.
    pub move_strafing: f32,
    /// Most recent post-`0.98F` `EntityLivingBase.moveForward`.
    pub move_forward: f32,
    /// Most recent `movementInput.jump`.
    pub jumping: bool,
    /// Most recent `movementInput.sneak`.
    pub sneaking: bool,
}

impl RidingController {
    /// Creates an unmounted `RidingController` for `local_player_id`.
    pub const fn new(local_player_id: i32) -> Self {
        Self {
            local_player_id,
            vehicle_id: None,
            vehicle_kind: None,
            horse_jump_power_counter: 0,
            horse_jump_power: 0.0,
            prev_jump: false,
            move_strafing: 0.0,
            move_forward: 0.0,
            jumping: false,
            sneaking: false,
        }
    }

    /// Processes an incoming `S1BPacketEntityAttach` (`0x1B`) packet.
    ///
    /// Matches `NetHandlerPlayClient.handleEntityAttach`:
    /// - Ignores leash attachments (`leash == true`) and packets for other entities.
    /// - When `vehicle_id < 0` (vanilla `-1`), dismounts the local player.
    /// - Otherwise mounts `vehicle_id` with `vehicle_kind`.
    ///
    /// Returns `true` if the local player newly transitioned from unmounted to mounted
    /// (the exact condition that triggers the vanilla `"Press Shift to dismount"` overlay).
    pub fn on_entity_attach(
        &mut self,
        entity_id: i32,
        vehicle_id: i32,
        leash: bool,
        vehicle_kind: VehicleKind,
    ) -> bool {
        if leash || entity_id != self.local_player_id {
            return false;
        }

        if vehicle_id < 0 {
            self.dismount();
            false
        } else {
            let newly_mounted = self.vehicle_id.is_none();
            self.vehicle_id = Some(vehicle_id);
            self.vehicle_kind = Some(vehicle_kind);
            if !self.is_riding_horse() {
                self.horse_jump_power = 0.0;
                self.horse_jump_power_counter = 0;
            }
            newly_mounted
        }
    }

    /// Updates the saddled state of the currently mounted horse (e.g. from `S1C` metadata).
    pub fn set_horse_saddled(&mut self, saddled: bool) {
        if matches!(self.vehicle_kind, Some(VehicleKind::Horse { .. })) {
            self.vehicle_kind = Some(VehicleKind::Horse { saddled });
            if !saddled {
                self.horse_jump_power = 0.0;
                self.horse_jump_power_counter = 0;
            }
        }
    }

    /// Immediately clears mount and horse-jump state.
    pub fn dismount(&mut self) {
        self.vehicle_id = None;
        self.vehicle_kind = None;
        self.horse_jump_power = 0.0;
        self.horse_jump_power_counter = 0;
    }

    /// Returns `true` while mounted on any entity (`Entity.isRiding()`).
    #[inline]
    pub const fn is_riding(&self) -> bool {
        self.vehicle_id.is_some()
    }

    /// Returns `true` when mounted on a saddled horse (`EntityPlayerSP.isRidingHorse()`).
    #[inline]
    pub const fn is_riding_horse(&self) -> bool {
        matches!(self.vehicle_kind, Some(VehicleKind::Horse { saddled: true }))
    }

    /// Currently mounted vehicle entity ID, if any.
    #[inline]
    pub const fn mounted_vehicle_id(&self) -> Option<i32> {
        self.vehicle_id
    }

    /// Exact `EntityPlayerSP.getHorseJumpPower()` (`0.0..=1.0`) for `GuiIngame.renderHorseJumpBar`.
    #[inline]
    pub const fn horse_jump_bar_progress(&self) -> f32 {
        self.horse_jump_power
    }

    /// Exact filled bar width in GUI pixels computed by `GuiIngame.renderHorseJumpBar`:
    /// `(int)(horseJumpPower * (182 + 1))`.
    #[inline]
    pub fn horse_jump_bar_filled_pixels(&self) -> i32 {
        (self.horse_jump_power * ((HORSE_JUMP_BAR_WIDTH + 1) as f32)) as i32
    }

    /// Evaluates the exact vanilla 1.8.9 horse jump power curve for `counter >= 1`:
    /// - `counter < 10`: `counter * 0.1F`
    /// - `counter >= 10`: `0.8F + 2.0F / (counter - 9) * 0.1F`
    #[inline]
    pub fn horse_jump_power_curve(counter: i32) -> f32 {
        if counter <= 0 {
            0.0_f32
        } else if counter < 10 {
            (counter as f32) * 0.1_f32
        } else {
            0.8_f32 + 2.0_f32 / ((counter - 9) as f32) * 0.1_f32
        }
    }

    /// Exact server-side `EntityHorse.setJumpPower(int)` mapping from `action_param` (`0..=100`)
    /// to horse jump scale (`0.4..=1.0`, saturating to `1.0` at `>= 90`).
    #[inline]
    pub fn horse_jump_velocity_scale(action_param: i32) -> f32 {
        let clamped = action_param.max(0);
        if clamped >= 90 {
            1.0_f32
        } else {
            0.4_f32 + 0.4_f32 * (clamped as f32) / 90.0_f32
        }
    }

    /// Builds `C0BPacketEntityAction(OPEN_INVENTORY)` (`action_id = 6`) when mounted on a horse
    /// (`EntityPlayerSP.sendHorseInventory`).
    pub fn open_horse_inventory_packet(&self) -> Option<EntityActionPacket> {
        if matches!(self.vehicle_kind, Some(VehicleKind::Horse { .. })) {
            Some(EntityActionPacket {
                entity_id: self.local_player_id,
                action_id: C0B_ACTION_OPEN_INVENTORY,
                action_param: 0,
            })
        } else {
            None
        }
    }

    /// Advances riding input and the horse jump bar by one 50ms (20 TPS) vanilla tick.
    ///
    /// Order matches `EntityPlayerSP.onUpdate()` -> `EntityPlayerSP.onLivingUpdate()` ->
    /// `EntityLivingBase.onLivingUpdate()` -> `C05` + `C0C` emission.
    pub fn tick(&mut self, input: RidingInput, yaw: f32, pitch: f32, on_ground: bool) -> RidingTickOutput {
        // 1. MovementInputFromOptions.updatePlayerMoveState()
        let prev_jump = self.prev_jump;

        let mut raw_strafe: f32 = 0.0;
        let mut raw_forward: f32 = 0.0;
        if input.forward {
            raw_forward += 1.0_f32;
        }
        if input.backward {
            raw_forward -= 1.0_f32;
        }
        if input.left {
            raw_strafe += 1.0_f32;
        }
        if input.right {
            raw_strafe -= 1.0_f32;
        }
        if input.sneak {
            raw_strafe = (raw_strafe as f64 * C0C_SNEAK_SCALE) as f32;
            raw_forward = (raw_forward as f64 * C0C_SNEAK_SCALE) as f32;
        }

        self.jumping = input.jump;
        self.sneaking = input.sneak;
        self.prev_jump = input.jump;

        // 2. EntityPlayerSP.onLivingUpdate() horse jump bar (lines 613-637)
        let mut horse_jump_pkt = None;
        if self.is_riding_horse() {
            if self.horse_jump_power_counter < 0 {
                self.horse_jump_power_counter += 1;
                if self.horse_jump_power_counter == 0 {
                    self.horse_jump_power = 0.0_f32;
                }
            }

            if prev_jump && !input.jump {
                self.horse_jump_power_counter = -10;
                let param = (self.horse_jump_power * 100.0_f32) as i32;
                horse_jump_pkt = Some(EntityActionPacket {
                    entity_id: self.local_player_id,
                    action_id: C0B_ACTION_RIDING_JUMP,
                    action_param: param.clamp(0, 100),
                });
            } else if !prev_jump && input.jump {
                self.horse_jump_power_counter = 0;
                self.horse_jump_power = 0.0_f32;
            } else if prev_jump {
                self.horse_jump_power_counter += 1;
                self.horse_jump_power = Self::horse_jump_power_curve(self.horse_jump_power_counter);
            }
        } else {
            self.horse_jump_power = 0.0_f32;
        }

        // 3. EntityLivingBase.onLivingUpdate() (lines 1463-1464): 0.98F scaling
        self.move_strafing = raw_strafe * C0C_STRAFE_SCALE;
        self.move_forward = raw_forward * C0C_FORWARD_SCALE;

        if !self.is_riding() {
            return RidingTickOutput::default();
        }

        // 4. EntityPlayerSP.onUpdate() (lines 109-112): C05 Look + C0C Input
        RidingTickOutput {
            horse_jump: horse_jump_pkt,
            look: Some(RidingLookPacket { yaw, pitch, on_ground }),
            steer: Some(SteerVehiclePacket {
                strafe: self.move_strafing,
                forward: self.move_forward,
                jump: input.jump,
                unmount: input.sneak,
            }),
        }
    }
}
