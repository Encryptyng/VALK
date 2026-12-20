//! Player movement packet selection and synchronization after a teleport.

use super::PlayerPhysicsState;

/// Squared position delta threshold in `EntityPlayerSP.onUpdateWalkingPlayer`.
const POS_SYNC_THRESHOLD_SQ: f64 = 9.0e-4;
/// Max ticks between forced position packets in `EntityPlayerSP.onUpdateWalkingPlayer`.
const POS_SYNC_MAX_TICKS: u32 = 20;

/// Entity action sent in `C0BPacketEntityAction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityAction {
    StartSneaking,
    StopSneaking,
    StartSprinting,
    StopSprinting,
}

/// Outbound client movement/action packets emitted by `EntityPlayerSP.onUpdateWalkingPlayer()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WalkingPacket {
    /// `C0BPacketEntityAction` (sprint / sneak state transitions).
    EntityAction(EntityAction),
    /// `C03PacketPlayer` (on-ground heartbeat only).
    OnGroundOnly { on_ground: bool },
    /// `C04PacketPlayerPosition` (position + on-ground).
    Position { x: f64, y: f64, z: f64, on_ground: bool },
    /// `C05PacketPlayerLook` (rotation + on-ground).
    Look { yaw: f32, pitch: f32, on_ground: bool },
    /// `C06PacketPlayerPosLook` (position + rotation + on-ground).
    PositionLook {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
}

/// Alias matching protocol/client naming conventions.
pub type MovementPacketOut = WalkingPacket;

impl PlayerPhysicsState {
    /// Synchronizes `last_reported_*` fields with the current position/rotation and
    /// resets `position_update_ticks = 0` (useful after server teleport confirmation).
    pub fn sync_last_reported(&mut self) {
        self.last_reported_pos_x = self.pos_x;
        self.last_reported_pos_y = self.bb.min_y;
        self.last_reported_pos_z = self.pos_z;
        self.last_reported_yaw = self.yaw;
        self.last_reported_pitch = self.pitch;
        self.server_sprint_state = self.sprinting;
        self.server_sneak_state = self.is_sneaking();
        self.position_update_ticks = 0;
    }

    /// Generates outbound movement packets matching `EntityPlayerSP.onUpdateWalkingPlayer()`
    /// (lines 118-186):
    /// 1. Sprint `C0B` if `sprinting != server_sprint_state`
    /// 2. Sneak `C0B` if `sneaking != server_sneak_state`
    /// 3. `C06` / `C04` / `C05` / `C03` using the exact `9.0E-4` squared distance threshold
    ///    and `position_update_ticks >= 20` cadence.
    pub fn build_walking_packets(&mut self) -> Vec<WalkingPacket> {
        self.build_walking_packets_for_view(true)
    }

    /// Exact `EntityPlayerSP.onUpdateWalkingPlayer()` (`EntityPlayerSP.java:118-186`) respecting
    /// `isCurrentViewEntity()`: when `is_current_view == false` (spectating another entity via `S43`),
    /// emits only `C0B` sprint/sneak transitions without mutating `last_reported_*` or `position_update_ticks`.
    pub fn build_walking_packets_for_view(&mut self, is_current_view: bool) -> Vec<WalkingPacket> {
        let mut packets = Vec::with_capacity(3);

        if self.sprinting != self.server_sprint_state {
            packets.push(WalkingPacket::EntityAction(if self.sprinting {
                EntityAction::StartSprinting
            } else {
                EntityAction::StopSprinting
            }));
            self.server_sprint_state = self.sprinting;
        }

        let is_sneaking = self.is_sneaking();
        if is_sneaking != self.server_sneak_state {
            packets.push(WalkingPacket::EntityAction(if is_sneaking {
                EntityAction::StartSneaking
            } else {
                EntityAction::StopSneaking
            }));
            self.server_sneak_state = is_sneaking;
        }

        if !is_current_view {
            return packets;
        }

        let dx = self.pos_x - self.last_reported_pos_x;
        let dy = self.bb.min_y - self.last_reported_pos_y;
        let dz = self.pos_z - self.last_reported_pos_z;
        let dyaw = (self.yaw - self.last_reported_yaw) as f64;
        let dpitch = (self.pitch - self.last_reported_pitch) as f64;

        let mut pos_changed =
            dx * dx + dy * dy + dz * dz > POS_SYNC_THRESHOLD_SQ || self.position_update_ticks >= POS_SYNC_MAX_TICKS;
        let rot_changed = dyaw != 0.0 || dpitch != 0.0;

        if self.is_riding {
            // EntityPlayerSP.onUpdateWalkingPlayer() lines 166-171:
            // When mounted, emit C06 with (motionX, -999.0, motionZ, yaw, pitch, onGround)
            // and suppress last_reported_pos / position_update_ticks reset.
            packets.push(WalkingPacket::PositionLook {
                x: self.motion_x,
                y: -999.0,
                z: self.motion_z,
                yaw: self.yaw,
                pitch: self.pitch,
                on_ground: self.on_ground,
            });
            pos_changed = false;
        } else if pos_changed && rot_changed {
            packets.push(WalkingPacket::PositionLook {
                x: self.pos_x,
                y: self.bb.min_y,
                z: self.pos_z,
                yaw: self.yaw,
                pitch: self.pitch,
                on_ground: self.on_ground,
            });
        } else if pos_changed {
            packets.push(WalkingPacket::Position {
                x: self.pos_x,
                y: self.bb.min_y,
                z: self.pos_z,
                on_ground: self.on_ground,
            });
        } else if rot_changed {
            packets.push(WalkingPacket::Look {
                yaw: self.yaw,
                pitch: self.pitch,
                on_ground: self.on_ground,
            });
        } else {
            packets.push(WalkingPacket::OnGroundOnly {
                on_ground: self.on_ground,
            });
        }

        self.position_update_ticks += 1;
        if pos_changed {
            self.last_reported_pos_x = self.pos_x;
            self.last_reported_pos_y = self.bb.min_y;
            self.last_reported_pos_z = self.pos_z;
            self.position_update_ticks = 0;
        }
        if rot_changed {
            self.last_reported_yaw = self.yaw;
            self.last_reported_pitch = self.pitch;
        }

        packets
    }
}
