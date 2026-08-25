//! Player movement physics — mirrors MC's `LivingEntity.travel()` + `Entity.moveRelative()`.
//!
//! Implements the exact movement algorithm from Minecraft 1.21.11:
//! - Input vector rotation by yaw
//! - Friction-influenced speed (ground vs air)
//! - Gravity application
//! - Friction multipliers (0.91 ground, 0.98 air)
//! - Jump mechanics

/// Default gravity (blocks/tick²). MC's `Attributes.GRAVITY` default.
pub const GRAVITY: f64 = 0.08;

/// Default jump strength (blocks/tick). MC's `Attributes.JUMP_STRENGTH` default.
pub const JUMP_STRENGTH: f64 = 0.42;

/// Player movement speed. MC's `Attributes.MOVEMENT_SPEED` for player.
pub const PLAYER_MOVEMENT_SPEED: f64 = 0.1;

/// Default block friction. MC's `BlockBehaviour.Properties.friction` default.
pub const DEFAULT_FRICTION: f64 = 0.6;

/// Ground friction multiplier. MC's `travelInAir()` uses `friction * 0.91`.
pub const GROUND_FRICTION_MULTIPLIER: f64 = 0.91;

/// Air friction multiplier for Y velocity. MC's `travelInAir()` uses `0.98`.
pub const AIR_FRICTION_Y: f64 = 0.98;

/// Flying speed (in air). MC's `getFlyingSpeed()` returns `0.02` for non-player-controlled.
pub const FLYING_SPEED: f64 = 0.02;

/// Sprint jump boost. MC adds `0.2 * sin/cos(yaw)` to velocity on sprint jump.
pub const SPRINT_JUMP_BOOST: f64 = 0.2;

/// Sprint speed multiplier. MC applies `Attributes.SPRINTING_SPEED_BONUS`
/// (0.3, operation ADD_MULTIPLIED_TOTAL) to `MOVEMENT_SPEED` while sprinting,
/// i.e. `speed * 1.3` — the metavox movement tick previously ignored
/// `input.sprinting` entirely, so walking and sprinting moved at the same
/// speed.
pub const SPRINT_SPEED_MULTIPLIER: f64 = 1.3;

/// Input state for player movement.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerInput {
    /// Forward/backward input (-1 to 1). W=1, S=-1.
    pub forward: f64,
    /// Strafe input (-1 to 1), MC convention: A(left)=+1, D(right)=-1.
    pub strafe: f64,
    /// Whether the player is jumping.
    pub jumping: bool,
    /// Whether the player is sprinting.
    pub sprinting: bool,
}

impl PlayerInput {
    /// Get the input vector length squared.
    pub fn length_sqr(&self) -> f64 {
        self.forward * self.forward + self.strafe * self.strafe
    }

    /// Normalize the input vector if length > 1.
    pub fn normalized(&self) -> (f64, f64) {
        let len_sq = self.length_sqr();
        if len_sq < 1e-7 {
            return (0.0, 0.0);
        }
        if len_sq > 1.0 {
            let len = len_sq.sqrt();
            (self.forward / len, self.strafe / len)
        } else {
            (self.forward, self.strafe)
        }
    }
}

/// Movement state for an entity.
#[derive(Clone, Copy, Debug)]
pub struct MovementState {
    pub position: (f64, f64, f64),
    pub velocity: (f64, f64, f64),
    pub yaw: f64,
    pub on_ground: bool,
}

impl Default for MovementState {
    fn default() -> Self {
        Self {
            position: (0.0, 0.0, 0.0),
            velocity: (0.0, 0.0, 0.0),
            yaw: 0.0,
            on_ground: false,
        }
    }
}

/// Calculate the friction-influenced speed multiplier.
/// Mirrors MC's `getFrictionInfluencedSpeed()`:
/// - On ground: `speed * (0.216 / friction³)`
/// - In air: `flying_speed` (0.02)
pub fn friction_influenced_speed(on_ground: bool, friction: f64, speed: f64) -> f64 {
    if on_ground {
        speed * (0.216 / (friction * friction * friction))
    } else {
        FLYING_SPEED
    }
}

/// Rotate an input vector by yaw angle.
/// Mirrors MC's `Entity.getInputVector()`.
pub fn rotate_input(forward: f64, strafe: f64, yaw_deg: f64) -> (f64, f64) {
    let yaw_rad = yaw_deg * std::f64::consts::PI / 180.0;
    let sin_yaw = yaw_rad.sin();
    let cos_yaw = yaw_rad.cos();

    // MC formula: x' = x*cos - z*sin, z' = z*cos + x*sin
    // where x = strafe (left=+1, right=-1), z = forward
    let x = strafe * cos_yaw - forward * sin_yaw;
    let z = forward * cos_yaw + strafe * sin_yaw;
    (x, z)
}

/// Apply one tick of movement physics.
/// Mirrors MC's `LivingEntity.travelInAir()` + `moveRelative()`.
///
/// Returns the new movement state after applying input, gravity, and friction.
pub fn tick_movement(
    state: &MovementState,
    input: &PlayerInput,
    friction: f64,
    speed: f64,
) -> MovementState {
    let mut new_state = *state;

    // Step 1: Calculate input vector and rotate by yaw.
    let (norm_forward, norm_right) = input.normalized();
    let (input_x, input_z) = rotate_input(norm_forward, norm_right, state.yaw);

    // Step 2: Calculate speed multiplier (MC `LivingEntity.travel`:
    // `isSprinting()` applies the SPRINTING_SPEED_BONUS attribute — ×1.3).
    let speed = if input.sprinting { speed * SPRINT_SPEED_MULTIPLIER } else { speed };
    let speed_mult = friction_influenced_speed(state.on_ground, friction, speed);

    // Step 3: Apply input to velocity (moveRelative).
    new_state.velocity.0 += input_x * speed_mult;
    new_state.velocity.2 += input_z * speed_mult;

    // Step 4: Handle jumping.
    if input.jumping && state.on_ground {
        let jump_vel = JUMP_STRENGTH.max(state.velocity.1);
        new_state.velocity.1 = jump_vel;

        // Sprint jump boost.
        if input.sprinting {
            let yaw_rad = state.yaw * std::f64::consts::PI / 180.0;
            new_state.velocity.0 += -yaw_rad.sin() * SPRINT_JUMP_BOOST;
            new_state.velocity.2 += yaw_rad.cos() * SPRINT_JUMP_BOOST;
        }
    }

    // Step 5: Apply gravity.
    new_state.velocity.1 -= GRAVITY;

    // Step 6: Apply friction.
    // Ground: xz *= friction * 0.91, y *= 0.98
    // Air: xz *= 0.91, y *= 0.98
    let xz_friction = if state.on_ground {
        friction * GROUND_FRICTION_MULTIPLIER
    } else {
        GROUND_FRICTION_MULTIPLIER
    };
    new_state.velocity.0 *= xz_friction;
    new_state.velocity.1 *= AIR_FRICTION_Y;
    new_state.velocity.2 *= xz_friction;

    // Step 7: Update position.
    new_state.position.0 += new_state.velocity.0;
    new_state.position.1 += new_state.velocity.1;
    new_state.position.2 += new_state.velocity.2;

    // Note: Collision detection and on_ground update would happen here
    // in a full implementation. For now, we assume the caller handles
    // collision resolution and sets on_ground appropriately.

    new_state
}

/// Apply collision resolution and update on_ground status.
/// This is a simplified AABB collision check against a heightmap.
///
/// `height_at` returns the Y coordinate of the highest solid block at (x, z).
pub fn resolve_collision<F>(state: &mut MovementState, height_at: F)
where
    F: Fn(i32, i32) -> i32,
{
    let bx = state.position.0.floor() as i32;
    let bz = state.position.2.floor() as i32;
    let ground_y = height_at(bx, bz) as f64;

    // Player feet position.
    let feet_y = state.position.1;

    // Check if player is on or below ground.
    if feet_y <= ground_y + 0.001 {
        state.position.1 = ground_y;
        state.velocity.1 = 0.0;
        state.on_ground = true;
    } else {
        state.on_ground = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MC `SPRINTING_SPEED_BONUS` (×1.3): sprinting must accelerate faster
    /// than walking on the same ground.
    #[test]
    fn sprint_accelerates_faster_than_walk() {
        let state = MovementState {
            position: (0.0, 64.0, 0.0),
            velocity: (0.0, 0.0, 0.0),
            yaw: 0.0,
            on_ground: true,
        };
        let walk = PlayerInput { forward: 1.0, ..Default::default() };
        let sprint = PlayerInput { forward: 1.0, sprinting: true, ..Default::default() };
        let after_walk = tick_movement(&state, &walk, DEFAULT_FRICTION, PLAYER_MOVEMENT_SPEED);
        let after_sprint = tick_movement(&state, &sprint, DEFAULT_FRICTION, PLAYER_MOVEMENT_SPEED);
        let vz_walk = after_walk.velocity.2.abs();
        let vz_sprint = after_sprint.velocity.2.abs();
        assert!(vz_sprint > vz_walk, "sprint {vz_sprint} should exceed walk {vz_walk}");
        // First tick: speed 0.1 (walk) / 0.13 (sprint) is added, then the
        // ground friction (friction × 0.91 = 0.6 × 0.91) scales the velocity.
        assert!((vz_sprint - 0.13 * 0.6 * 0.91).abs() < 1e-9);
        assert!((vz_walk - 0.1 * 0.6 * 0.91).abs() < 1e-9);
    }

    #[test]
    fn test_friction_influenced_speed() {
        // On ground with default friction (0.6):
        // speed * (0.216 / 0.6³) = speed * (0.216 / 0.216) = speed * 1.0
        let ground_speed = friction_influenced_speed(true, DEFAULT_FRICTION, PLAYER_MOVEMENT_SPEED);
        assert!((ground_speed - PLAYER_MOVEMENT_SPEED).abs() < 1e-6);

        // In air: always 0.02
        let air_speed = friction_influenced_speed(false, DEFAULT_FRICTION, PLAYER_MOVEMENT_SPEED);
        assert!((air_speed - FLYING_SPEED).abs() < 1e-6);
    }

    #[test]
    fn test_rotate_input() {
        // MC yaw convention: yaw=0 is south (+Z), yaw=90 is west (-X),
        // yaw=180 is north (-Z), yaw=270 is east (+X).

        // Facing south (yaw=0): forward should be +Z
        let (x, z) = rotate_input(1.0, 0.0, 0.0);
        assert!(x.abs() < 1e-6, "x should be ~0, got {}", x);
        assert!((z - 1.0).abs() < 1e-6, "z should be ~1, got {}", z);

        // Facing west (yaw=90): forward should be -X
        let (x, z) = rotate_input(1.0, 0.0, 90.0);
        assert!((x + 1.0).abs() < 1e-6, "x should be ~-1, got {}", x);
        assert!(z.abs() < 1e-6, "z should be ~0, got {}", z);

        // Facing north (yaw=180): forward should be -Z
        let (x, z) = rotate_input(1.0, 0.0, 180.0);
        assert!(x.abs() < 1e-6, "x should be ~0, got {}", x);
        assert!((z + 1.0).abs() < 1e-6, "z should be ~-1, got {}", z);

        // Facing east (yaw=270): forward should be +X
        let (x, z) = rotate_input(1.0, 0.0, 270.0);
        assert!((x - 1.0).abs() < 1e-6, "x should be ~1, got {}", x);
        assert!(z.abs() < 1e-6, "z should be ~0, got {}", z);

        // Strafe convention (MC): strafe=+1 (A/left) moves left, -1 (D/right) moves right.
        // Facing south (yaw=0): left is +X (east), right is -X (west).
        let (x, z) = rotate_input(0.0, 1.0, 0.0);
        assert!((x - 1.0).abs() < 1e-6, "left strafe should be +X, got {}", x);
        assert!(z.abs() < 1e-6, "z should be ~0, got {}", z);
        let (x, z) = rotate_input(0.0, -1.0, 0.0);
        assert!((x + 1.0).abs() < 1e-6, "right strafe should be -X, got {}", x);
        assert!(z.abs() < 1e-6, "z should be ~0, got {}", z);
    }

    #[test]
    fn test_tick_movement_gravity() {
        let state = MovementState {
            position: (0.0, 100.0, 0.0),
            velocity: (0.0, 0.0, 0.0),
            yaw: 0.0,
            on_ground: false,
        };
        let input = PlayerInput::default();

        let new_state = tick_movement(&state, &input, DEFAULT_FRICTION, PLAYER_MOVEMENT_SPEED);

        // After one tick, velocity.y should be -GRAVITY * AIR_FRICTION_Y
        // = -0.08 * 0.98 = -0.0784
        let expected_vy = -GRAVITY * AIR_FRICTION_Y;
        assert!(
            (new_state.velocity.1 - expected_vy).abs() < 1e-6,
            "velocity.y should be {}, got {}",
            expected_vy,
            new_state.velocity.1
        );

        // Position should have moved down.
        assert!(new_state.position.1 < 100.0);
    }

    #[test]
    fn test_tick_movement_jump() {
        let state = MovementState {
            position: (0.0, 64.0, 0.0),
            velocity: (0.0, 0.0, 0.0),
            yaw: 0.0,
            on_ground: true,
        };
        let input = PlayerInput {
            forward: 0.0,
            strafe: 0.0,
            jumping: true,
            sprinting: false,
        };

        let new_state = tick_movement(&state, &input, DEFAULT_FRICTION, PLAYER_MOVEMENT_SPEED);

        // After jump, velocity.y should be JUMP_STRENGTH * AIR_FRICTION_Y - GRAVITY * AIR_FRICTION_Y
        // = (0.42 - 0.08) * 0.98 = 0.3332
        // Actually: jump sets vy = 0.42, then gravity: vy -= 0.08 = 0.34, then friction: vy *= 0.98 = 0.3332
        let expected_vy = (JUMP_STRENGTH - GRAVITY) * AIR_FRICTION_Y;
        assert!(
            (new_state.velocity.1 - expected_vy).abs() < 1e-6,
            "velocity.y should be {}, got {}",
            expected_vy,
            new_state.velocity.1
        );
    }

    #[test]
    fn test_tick_movement_walking() {
        let state = MovementState {
            position: (0.0, 64.0, 0.0),
            velocity: (0.0, 0.0, 0.0),
            yaw: 0.0,
            on_ground: true,
        };
        let input = PlayerInput {
            forward: 1.0,
            strafe: 0.0,
            jumping: false,
            sprinting: false,
        };

        let new_state = tick_movement(&state, &input, DEFAULT_FRICTION, PLAYER_MOVEMENT_SPEED);

        // Should have moved in +Z direction (forward at yaw=0).
        assert!(new_state.position.2 > 0.0, "should move forward");
        assert!(new_state.velocity.2 > 0.0, "should have forward velocity");
    }

    #[test]
    fn test_resolve_collision() {
        let mut state = MovementState {
            position: (8.5, 63.5, 8.5),
            velocity: (0.0, -0.1, 0.0),
            yaw: 0.0,
            on_ground: false,
        };

        // Heightmap returns 64 at (8, 8).
        resolve_collision(&mut state, |x, z| {
            if x == 8 && z == 8 {
                64
            } else {
                0
            }
        });

        // Player should be snapped to ground level.
        assert!((state.position.1 - 64.0).abs() < 1e-6, "should snap to ground");
        assert!(state.on_ground, "should be on ground");
        assert!(state.velocity.1.abs() < 1e-6, "vertical velocity should be zero");
    }

    #[test]
    fn test_input_normalization() {
        // Diagonal input should be normalized.
        let input = PlayerInput {
            forward: 1.0,
            strafe: 1.0,
            jumping: false,
            sprinting: false,
        };
        let (f, r) = input.normalized();
        let len = (f * f + r * r).sqrt();
        assert!((len - 1.0).abs() < 1e-6, "normalized length should be 1, got {}", len);

        // Single axis input should not be normalized.
        let input = PlayerInput {
            forward: 1.0,
            strafe: 0.0,
            jumping: false,
            sprinting: false,
        };
        let (f, r) = input.normalized();
        assert!((f - 1.0).abs() < 1e-6);
        assert!(r.abs() < 1e-6);
    }
}
