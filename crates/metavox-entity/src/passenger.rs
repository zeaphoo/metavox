//! Vehicle/passenger (riding) model — transcribed from MC 1.21.11
//! `net.minecraft.world.entity.Entity` passenger/vehicle code, plus the
//! passenger attachment points of `AbstractBoat`, `AbstractMinecart`, `Camel`,
//! `Strider` and the `EntityType` registration table, and
//! `DismountHelper`-based dismount search.
//!
//! ## Mapping to MC
//!
//! - `Entity.passengers` (ImmutableList)  → [`Passengers`] component
//! - `Entity.vehicle`                      → [`VehicleRef`] component
//! - `Entity.boardingCooldown`             → [`BoardingCooldown`] component
//! - `Entity.startRiding` / `stopRiding` / `addPassenger` / `removePassenger`
//!   / `ejectPassengers`                  → free functions over [`RideGraph`]
//! - `Entity.getPassengers` / `isPassenger` / `isVehicle` / `getFirstPassenger`
//!   / `getRootVehicle` / `isPassengerOfSameVehicle` / `hasIndirectPassenger`
//!   / `getIndirectPassengers` / `countPlayerPassengers` → free functions
//! - attachment offsets                   → [`passenger_attachment_points`],
//!   [`boat_passenger_attachment`], [`camel_passenger_attachment`],
//!   [`minecart_passenger_attachment`], [`vehicle_attachment_point`]
//! - dismount                             → [`offsets_for_direction`],
//!   [`find_safe_dismount_location`], [`minecart_dismount_location`]
//!
//! Entity references are raw packed entity ids (`crate::Entity::id()`), so
//! the components stay serde-friendly (`crate::Entity` itself has no serde
//! derives).

use serde::{Deserialize, Serialize};

/// Raw packed entity id (`crate::Entity::id()`) used by the riding components.
pub type EntityRef = u64;

// ---------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------

/// MC `Entity.passengers` — the list of entities riding this one. In vanilla
/// almost everything holds at most one passenger (boats hold two).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passengers {
    pub list: Vec<EntityRef>,
}

impl Passengers {
    pub fn new() -> Self {
        Self::default()
    }

    /// MC `Entity.isVehicle()` — `!this.passengers.isEmpty()`.
    pub fn is_vehicle(&self) -> bool {
        !self.list.is_empty()
    }

    /// MC `Entity.getPassengers()`.
    pub fn get(&self) -> &[EntityRef] {
        &self.list
    }

    /// MC `Entity.getFirstPassenger()` — head of the list or null.
    pub fn first(&self) -> Option<EntityRef> {
        self.list.first().copied()
    }

    /// MC `Entity.hasPassenger(Entity)` — `this.passengers.contains(entity)`.
    pub fn contains(&self, entity: EntityRef) -> bool {
        self.list.contains(&entity)
    }

    /// MC `Entity.hasPassenger(Predicate)`.
    pub fn contains_where(&self, mut predicate: impl FnMut(EntityRef) -> bool) -> bool {
        self.list.iter().copied().any(&mut predicate)
    }
}

/// MC `Entity.vehicle` — the single entity this one rides (`null` when not
/// riding).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VehicleRef {
    pub vehicle: Option<EntityRef>,
}

impl VehicleRef {
    pub fn new() -> Self {
        Self::default()
    }

    /// MC `Entity.isPassenger()` — `this.getVehicle() != null`.
    pub fn is_passenger(&self) -> bool {
        self.vehicle.is_some()
    }

    /// MC `Entity.getVehicle()`.
    pub fn get(&self) -> Option<EntityRef> {
        self.vehicle
    }
}

/// MC `Entity.boardingCooldown` — set to 60 by `removePassenger` and counted
/// down each tick; `canRide` requires it to be <= 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardingCooldown(pub i32);

/// MC `removePassenger` sets `entity.boardingCooldown = 60`.
pub const BOARDING_COOLDOWN_AFTER_DISMOUNT: i32 = 60;

/// MC `ItemBasedSteering` — the carrot/warped-fungus-on-a-stick boost state
/// of a rideable mob (`Pig.steering`, `Strider.steering`). MC stores
/// `boosting` as a plain field and `boostTimeTotal` in synched entity data;
/// both live here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteeringBoost {
    pub boosting: bool,
    pub boost_time: i32,
    pub boost_time_total: i32,
}

impl SteeringBoost {
    /// MC `ItemBasedSteering.MIN_BOOST_TIME`.
    pub const MIN_BOOST_TIME: i32 = 140;
    /// MC `ItemBasedSteering.MAX_BOOST_TIME` (`MIN_BOOST_TIME + 560`).
    pub const MAX_BOOST_TIME: i32 = 700;

    /// MC `ItemBasedSteering.boost`: fails while already boosting; otherwise
    /// sets `boosting`, `boostTime = 0` and
    /// `boostTimeTotal = random.nextInt(841) + 140` (the random draw is
    /// supplied by the caller).
    pub fn boost(&mut self, boost_time_total: i32) -> bool {
        if self.boosting {
            return false;
        }
        self.boosting = true;
        self.boost_time = 0;
        self.boost_time_total = boost_time_total;
        true
    }

    /// MC `ItemBasedSteering.tickBoost` —
    /// `if (this.boosting && this.boostTime++ > this.boostTimeTotal())
    /// this.boosting = false;` (post-increment: the comparison uses the old
    /// value).
    pub fn tick_boost(&mut self) {
        if self.boosting {
            let old = self.boost_time;
            self.boost_time = old + 1;
            if old > self.boost_time_total {
                self.boosting = false;
            }
        }
    }

    /// MC `ItemBasedSteering.boostFactor` —
    /// `boosting ? 1.0F + 1.15F * Mth.sin((double)((float)(boostTime /
    /// boostTimeTotal) * 3.1415927F)) : 1.0F` (f32 arithmetic throughout).
    pub fn boost_factor(&self) -> f32 {
        if self.boosting {
            let t = self.boost_time as f32 / self.boost_time_total as f32;
            1.0 + 1.15 * (t * 3.141_592_7_f32).sin()
        } else {
            1.0
        }
    }
}

impl BoardingCooldown {
    /// MC `Entity.tick` — `if (this.boardingCooldown > 0) --this.boardingCooldown;`
    pub fn tick(&mut self) {
        if self.0 > 0 {
            self.0 -= 1;
        }
    }

    /// MC `Entity.canRide(Entity)` — `!this.isShiftKeyDown() &&
    /// this.boardingCooldown <= 0`. The shift key is supplied by the caller
    /// (it lives on the player component).
    pub fn can_ride(&self, shift_key_down: bool) -> bool {
        !shift_key_down && self.0 <= 0
    }
}

// ---------------------------------------------------------------------------
// Graph access — mirrors Entity method linkage across entities
// ---------------------------------------------------------------------------

/// Access to the per-entity riding components, so MC `Entity` methods that
/// walk the vehicle chain can be reproduced outside of MC's object graph.
/// The orchestrator implements this for the ECS world.
pub trait RideGraph {
    fn vehicle_of(&self, e: EntityRef) -> Option<EntityRef>;
    fn passengers_of(&self, e: EntityRef) -> Vec<EntityRef>;
    fn set_vehicle_of(&mut self, e: EntityRef, v: Option<EntityRef>);
    fn set_passengers_of(&mut self, e: EntityRef, p: Vec<EntityRef>);
    fn boarding_cooldown_of(&self, e: EntityRef) -> i32;
    fn set_boarding_cooldown(&mut self, e: EntityRef, c: i32);
    fn is_shift_key_down(&self, e: EntityRef) -> bool;

    /// MC `Entity instanceof Player` (drives `addPassenger` head insertion
    /// and `countPlayerPassengers`).
    fn is_player(&self, e: EntityRef) -> bool;

    /// MC `level().isClientSide()` (affects `startRiding` serialize check and
    /// `addPassenger` player reordering — both server-only).
    fn is_client_side(&self) -> bool {
        false
    }

    /// MC `entity.type.canSerialize()` (checked server-side by
    /// `startRiding`).
    fn can_serialize(&self, _e: EntityRef) -> bool {
        true
    }

    /// MC `Entity.couldAcceptPassenger()` — default `true`.
    fn could_accept_passenger(&self, _e: EntityRef) -> bool {
        true
    }

    /// Capacity used by the MC default `Entity.canAddPassenger` —
    /// `this.passengers.isEmpty()` == capacity 1. Boats override this to 2
    /// (`getMaxPassengers`); chest boats back to 1.
    fn max_passengers(&self, _e: EntityRef) -> usize {
        1
    }
}

// ---------------------------------------------------------------------------
// Queries — MC Entity passenger getters
// ---------------------------------------------------------------------------

/// MC `Entity.isPassenger()`.
pub fn is_passenger<G: RideGraph + ?Sized>(graph: &G, e: EntityRef) -> bool {
    graph.vehicle_of(e).is_some()
}

/// MC `Entity.isVehicle()`.
pub fn is_vehicle<G: RideGraph + ?Sized>(graph: &G, e: EntityRef) -> bool {
    !graph.passengers_of(e).is_empty()
}

/// MC `Entity.getFirstPassenger()`.
pub fn get_first_passenger<G: RideGraph + ?Sized>(graph: &G, e: EntityRef) -> Option<EntityRef> {
    graph.passengers_of(e).first().copied()
}

/// MC `Entity.hasPassenger(Entity)`.
pub fn has_passenger<G: RideGraph + ?Sized>(graph: &G, e: EntityRef, p: EntityRef) -> bool {
    graph.passengers_of(e).contains(&p)
}

/// MC `Entity.hasPassenger(Predicate)`.
pub fn has_passenger_where<G: RideGraph + ?Sized>(
    graph: &G,
    e: EntityRef,
    mut predicate: impl FnMut(EntityRef) -> bool,
) -> bool {
    graph.passengers_of(e).iter().copied().any(&mut predicate)
}

/// MC `Entity.getSelfAndPassengers()` — `Stream.concat(Stream.of(this),
/// getIndirectPassengersStream())`; pre-order depth-first.
pub fn self_and_passengers<G: RideGraph + ?Sized>(graph: &G, e: EntityRef) -> Vec<EntityRef> {
    let mut out = vec![e];
    for p in graph.passengers_of(e) {
        out.extend(self_and_passengers(graph, p));
    }
    out
}

/// MC `Entity.getIndirectPassengers()` — all transitive passengers
/// (excluding `e`), MC stream order.
pub fn indirect_passengers<G: RideGraph + ?Sized>(graph: &G, e: EntityRef) -> Vec<EntityRef> {
    let mut out = Vec::new();
    for p in graph.passengers_of(e) {
        out.extend(self_and_passengers(graph, p));
    }
    out
}

/// MC `Entity.getPassengersAndSelf()` — post-order (passengers depth-first,
/// self last).
pub fn passengers_and_self<G: RideGraph + ?Sized>(graph: &G, e: EntityRef) -> Vec<EntityRef> {
    let mut out = Vec::new();
    for p in graph.passengers_of(e) {
        out.extend(passengers_and_self(graph, p));
    }
    out.push(e);
    out
}

/// MC `Entity.countPlayerPassengers()`.
pub fn count_player_passengers<G: RideGraph + ?Sized>(graph: &G, e: EntityRef) -> usize {
    indirect_passengers(graph, e)
        .iter()
        .filter(|p| graph.is_player(**p))
        .count()
}

/// MC `Entity.hasExactlyOnePlayerPassenger()`.
pub fn has_exactly_one_player_passenger<G: RideGraph + ?Sized>(graph: &G, e: EntityRef) -> bool {
    count_player_passengers(graph, e) == 1
}

/// MC `Entity.getRootVehicle()` — walk up `vehicle` until the top.
pub fn get_root_vehicle<G: RideGraph + ?Sized>(graph: &G, mut e: EntityRef) -> EntityRef {
    while let Some(v) = graph.vehicle_of(e) {
        e = v;
    }
    e
}

/// MC `Entity.isPassengerOfSameVehicle(Entity)` —
/// `this.getRootVehicle() == entity.getRootVehicle()`.
pub fn is_passenger_of_same_vehicle<G: RideGraph + ?Sized>(
    graph: &G,
    a: EntityRef,
    b: EntityRef,
) -> bool {
    get_root_vehicle(graph, a) == get_root_vehicle(graph, b)
}

/// MC `Entity.hasIndirectPassenger(Entity)`:
///
/// ```java
/// if (!entity.isPassenger()) return false;
/// Entity entity1 = entity.getVehicle();
/// return entity1 == this ? true : this.hasIndirectPassenger(entity1);
/// ```
pub fn has_indirect_passenger<G: RideGraph + ?Sized>(
    graph: &G,
    vehicle: EntityRef,
    candidate: EntityRef,
) -> bool {
    if !is_passenger(graph, candidate) {
        return false;
    }
    let mut current = graph.vehicle_of(candidate).unwrap();
    // Bounded walk: MC assumes an acyclic chain (startRiding rejects cycles).
    for _ in 0..1024 {
        if current == vehicle {
            return true;
        }
        match graph.vehicle_of(current) {
            Some(next) => current = next,
            None => return false,
        }
    }
    false
}

/// MC `Entity.getControlledVehicle()` — `vehicle != null &&
/// vehicle.getControllingPassenger() == this ? vehicle : null`. The
/// controlling passenger is supplied by the caller (entity-type specific).
pub fn get_controlled_vehicle<G: RideGraph + ?Sized>(
    graph: &G,
    e: EntityRef,
    mut controlling_passenger_of: impl FnMut(EntityRef) -> Option<EntityRef>,
) -> Option<EntityRef> {
    let v = graph.vehicle_of(e)?;
    (controlling_passenger_of(v) == Some(e)).then_some(v)
}

// ---------------------------------------------------------------------------
// Mutations — MC Entity startRiding/addPassenger/removePassenger/etc.
// ---------------------------------------------------------------------------

/// MC `Entity.addPassenger(Entity)`.
///
/// Precondition (MC throws `IllegalStateException`): the passenger's vehicle
/// must already be `vehicle` ("Use x.startRiding(y), not y.addPassenger(x)").
///
/// Server-side player reordering: `if (!level.isClientSide && entity
/// instanceof Player && !(getFirstPassenger() instanceof Player))
/// arraylist.add(0, entity)` — a newly boarding player jumps the queue unless
/// the first passenger is already a player.
pub fn add_passenger<G: RideGraph + ?Sized>(graph: &mut G, vehicle: EntityRef, passenger: EntityRef) {
    assert_eq!(
        graph.vehicle_of(passenger),
        Some(vehicle),
        "Use x.start_riding(y), not add_passenger(y, x)"
    );
    let mut list = graph.passengers_of(vehicle);
    if !graph.is_client_side() && graph.is_player(passenger) {
        let first_is_player = list
            .first()
            .is_some_and(|first| graph.is_player(*first));
        if !first_is_player {
            list.insert(0, passenger);
            graph.set_passengers_of(vehicle, list);
            return;
        }
    }
    list.push(passenger);
    graph.set_passengers_of(vehicle, list);
}

/// MC `Entity.removePassenger(Entity)`.
///
/// Precondition (MC throws `IllegalStateException`): the passenger must no
/// longer reference this vehicle ("Use x.stopRiding(y), not
/// y.removePassenger(x)"). Sets `entity.boardingCooldown = 60`.
pub fn remove_passenger<G: RideGraph + ?Sized>(graph: &mut G, vehicle: EntityRef, passenger: EntityRef) {
    assert_ne!(
        graph.vehicle_of(passenger),
        Some(vehicle),
        "Use x.stop_riding(y), not remove_passenger(y, x)"
    );
    let list = graph.passengers_of(vehicle);
    if list.len() == 1 && list[0] == passenger {
        graph.set_passengers_of(vehicle, Vec::new());
    } else {
        let filtered: Vec<EntityRef> = list.into_iter().filter(|p| *p != passenger).collect();
        graph.set_passengers_of(vehicle, filtered);
    }
    graph.set_boarding_cooldown(passenger, BOARDING_COOLDOWN_AFTER_DISMOUNT);
}

/// MC `Entity.startRiding(Entity)` — `startRiding(entity, false, true)`.
pub fn start_riding<G: RideGraph + ?Sized>(graph: &mut G, rider: EntityRef, vehicle: EntityRef) -> bool {
    start_riding_with(graph, rider, vehicle, false)
}

/// MC `Entity.startRiding(Entity entity, boolean force, boolean emitEvents)`.
///
/// Transcribed gate by gate:
/// 1. `entity == this.vehicle` → false
/// 2. `!entity.couldAcceptPassenger()` → false
/// 3. server side && `!entity.type.canSerialize()` → false
/// 4. cycle check: walking up from `entity`, if any ancestor vehicle is
///    `this` → false
/// 5. `!force && (!this.canRide(entity) || !entity.canAddPassenger(this))`
///    → false (`canAddPassenger` default = `passengers.isEmpty()`, boats use
///    `getMaxPassengers`)
/// 6. `if (this.isPassenger()) this.stopRiding()`
/// 7. `this.setPose(STANDING)` (pose lives outside this module)
/// 8. `this.vehicle = entity; this.vehicle.addPassenger(this)`
/// 9. `emitEvents` → `GameEvent.ENTITY_MOUNT` + START_RIDING advancement
///    trigger (not modeled here; the return value is the mount result)
pub fn start_riding_with<G: RideGraph + ?Sized>(
    graph: &mut G,
    rider: EntityRef,
    vehicle: EntityRef,
    force: bool,
) -> bool {
    if graph.vehicle_of(rider) == Some(vehicle) {
        return false;
    }
    if !graph.could_accept_passenger(vehicle) {
        return false;
    }
    if !graph.is_client_side() && !graph.can_serialize(vehicle) {
        return false;
    }
    // Cycle check: rider must not be an ancestor vehicle of `vehicle`.
    let mut cursor = vehicle;
    while let Some(v) = graph.vehicle_of(cursor) {
        if v == rider {
            return false;
        }
        cursor = v;
    }
    if !force {
        let can_ride = BoardingCooldown(graph.boarding_cooldown_of(rider))
            .can_ride(graph.is_shift_key_down(rider));
        let can_add = graph.passengers_of(vehicle).len() < graph.max_passengers(vehicle);
        if !can_ride || !can_add {
            return false;
        }
    }
    if is_passenger(graph, rider) {
        stop_riding(graph, rider);
    }
    // (MC sets pose STANDING here.)
    graph.set_vehicle_of(rider, Some(vehicle));
    add_passenger(graph, vehicle, rider);
    true
}

/// MC `Entity.stopRiding()` → `removeVehicle()`:
/// `vehicle = null; oldVehicle.removePassenger(this)` (which sets the
/// boarding cooldown to 60). The `ENTITY_DISMOUNT` game event is not modeled.
pub fn stop_riding<G: RideGraph + ?Sized>(graph: &mut G, rider: EntityRef) {
    if let Some(vehicle) = graph.vehicle_of(rider) {
        graph.set_vehicle_of(rider, None);
        remove_passenger(graph, vehicle, rider);
    }
}

/// MC `Entity.ejectPassengers()` — iterate the passenger list back-to-front,
/// `stopRiding` each.
pub fn eject_passengers<G: RideGraph + ?Sized>(graph: &mut G, vehicle: EntityRef) {
    let list = graph.passengers_of(vehicle);
    for i in (0..list.len()).rev() {
        stop_riding(graph, list[i]);
    }
}

// ---------------------------------------------------------------------------
// Passenger attachment points (offsets) — data transcribed from MC sources
// ---------------------------------------------------------------------------

/// MC `Vec3.yRot(float)` — rotates around the Y axis by `radians` (MC casts
/// the float angle to double before `cos`/`sin`).
pub fn y_rot_vec3(v: [f64; 3], radians: f32) -> [f64; 3] {
    let cos = (radians as f64).cos();
    let sin = (radians as f64).sin();
    [v[0] * cos + v[2] * sin, v[1], v[2] * cos - v[0] * sin]
}

/// Rotate a vehicle-space attachment point by a yaw in degrees, exactly like
/// MC's `vec.yRot(-yRot * 0.017453292F)` / `EntityAttachments.transformPoint`
/// (float multiplication first, then float→double for the trig).
pub fn rotate_by_yaw(v: [f64; 3], yaw_degrees: f32) -> [f64; 3] {
    y_rot_vec3(v, -yaw_degrees * 0.017_453_292_f32)
}

/// MC `EntityAttachment` fallback `AT_HEIGHT` — the default passenger point
/// for types that register no `passengerAttachments`: `(0, height, 0)`.
pub fn default_passenger_attachment(vehicle_height: f64) -> [f64; 3] {
    [0.0, vehicle_height, 0.0]
}

/// MC `EntityAttachment.VEHICLE` fallback `AT_FEET` — `(0, 0, 0)`. Players
/// (and mannequins) override this with `Avatar.DEFAULT_VEHICLE_ATTACHMENT`.
pub const DEFAULT_VEHICLE_ATTACHMENT: [f64; 3] = [0.0, 0.0, 0.0];

/// MC `Avatar.DEFAULT_VEHICLE_ATTACHMENT` — the point on a player/mannequin
/// where the vehicle attaches (used by `Entity.getVehicleAttachmentPoint` for
/// players).
pub const PLAYER_VEHICLE_ATTACHMENT: [f64; 3] = [0.0, 0.6, 0.0];

/// MC `Entity.getVehicleAttachmentPoint(Entity)` —
/// `getAttachments().get(VEHICLE, 0, yRot)`. Only players/mannequins have a
/// non-zero vehicle attachment in 1.21.11.
pub fn vehicle_attachment_point(entity_type: &str) -> [f64; 3] {
    match entity_type {
        "player" | "mannequin" => PLAYER_VEHICLE_ATTACHMENT,
        _ => DEFAULT_VEHICLE_ATTACHMENT,
    }
}

/// Passenger attachment points transcribed from MC 1.21.11
/// `EntityType.register(...).passengerAttachments(...)` (EntityType.java).
/// Types absent here either use [`default_passenger_attachment`] (e.g.
/// `strider` → AT_HEIGHT fallback) or a code override (boats, camel — see
/// [`boat_passenger_attachment`] / [`camel_passenger_attachment`]).
///
/// There is no rideable skull entity in vanilla 1.21.11, so no offset exists
/// for one.
pub fn passenger_attachment_points(entity_type: &str) -> Option<&'static [[f64; 3]]> {
    Some(match entity_type {
        "cat" => &[[0.0, 0.5125, 0.0]],
        "chicken" => &[[0.0, 0.7, -0.1]],
        "cow" | "mooshroom" => &[[0.0, 1.36875, 0.0]],
        "donkey" => &[[0.0, 1.1125, 0.0]],
        "drowned" | "piglin" | "piglin_brute" | "zombie" => &[[0.0, 2.0125, 0.0]],
        "elder_guardian" => &[[0.0, 2.350625, 0.0]],
        "enderman" => &[[0.0, 2.80625, 0.0]],
        "endermite" | "silverfish" => &[[0.0, 0.2375, 0.0]],
        "ender_dragon" => &[[0.0, 3.0, 0.0]],
        "evoker" | "illusioner" | "pillager" | "vindicator" | "zombified_piglin" => {
            &[[0.0, 2.0, 0.0]]
        }
        "fox" => &[[0.0, 0.6375, -0.25]],
        "frog" => &[[0.0, 0.375, -0.25]],
        "ghast" => &[[0.0, 4.0625, 0.0]],
        "happy_ghast" => &[
            [0.0, 4.0, 1.7],
            [-1.7, 4.0, 0.0],
            [0.0, 4.0, -1.7],
            [1.7, 4.0, 0.0],
        ],
        "goat" => &[[0.0, 1.1125, 0.0]],
        "guardian" => &[[0.0, 0.975, 0.0]],
        "hoglin" | "zoglin" => &[[0.0, 1.49375, 0.0]],
        "horse" => &[[0.0, 1.44375, 0.0]],
        "husk" => &[[0.0, 2.075, 0.0]],
        "llama" | "trader_llama" => &[[0.0, 1.37, -0.3]],
        "chest_minecart"
        | "command_block_minecart"
        | "furnace_minecart"
        | "hopper_minecart"
        | "minecart"
        | "spawner_minecart"
        | "tnt_minecart" => &[[0.0, 0.1875, 0.0]],
        "mule" => &[[0.0, 1.2125, 0.0]],
        "nautilus" | "zombie_nautilus" => &[[0.0, 1.1375, 0.0]],
        "ocelot" => &[[0.0, 0.6375, 0.0]],
        "parrot" => &[[0.0, 0.4625, 0.0]],
        "phantom" => &[[0.0, 0.3375, 0.0]],
        "pig" => &[[0.0, 0.86875, 0.0]],
        "ravager" => &[[0.0, 2.2625, -0.0625]],
        "sheep" => &[[0.0, 1.2375, 0.0]],
        "skeleton_horse" | "zombie_horse" => &[[0.0, 1.31875, 0.0]],
        "sniffer" => &[[0.0, 2.09375, 0.0]],
        "spider" => &[[0.0, 0.765, 0.0]],
        "turtle" => &[[0.0, 0.55625, -0.25]],
        "vex" => &[[0.0, 0.7375, 0.0]],
        "warden" => &[[0.0, 3.15, 0.0]],
        "witch" => &[[0.0, 2.2625, 0.0]],
        "wolf" => &[[0.0, 0.81875, -0.0625]],
        "zombie_villager" => &[[0.0, 2.125, 0.0]],
        _ => return None,
    })
}

/// The clamped pick MC's `EntityAttachments.getClamped` performs for
/// multi-point attachment lists (e.g. happy_ghast).
pub fn pick_attachment_point(points: &[[f64; 3]], passenger_index: usize) -> [f64; 3] {
    assert!(!points.is_empty(), "Had no attachment points of type: PASSENGER");
    points[passenger_index.min(points.len() - 1)]
}

/// Boat height used in EntityType.java for every boat/raft variant
/// (`sized(1.375F, 0.5625F)`).
pub const BOAT_HEIGHT: f64 = 0.5625;

/// MC `Boat.rideHeight` / `ChestBoat.rideHeight` — `height / 3.0`.
pub fn boat_ride_height(vehicle_height: f64) -> f64 {
    vehicle_height / 3.0
}

/// MC `AbstractBoat.getSinglePassengerXOffset` — 0.0 for boats/rafts,
/// 0.15 for chest variants (`AbstractChestBoat` override).
pub fn boat_single_passenger_x_offset(chest_boat: bool) -> f32 {
    if chest_boat {
        0.15
    } else {
        0.0
    }
}

/// MC `AbstractBoat.getPassengerAttachmentPoint` transcribed:
///
/// ```java
/// float f1 = this.getSinglePassengerXOffset();
/// if (this.getPassengers().size() > 1) {
///     int i = this.getPassengers().indexOf(entity);
///     if (i == 0) f1 = 0.2F; else f1 = -0.6F;
///     if (entity instanceof Animal) f1 += 0.2F;
/// }
/// return new Vec3(0.0D, this.rideHeight(dims), f1).yRot(-this.getYRot() * 0.017453292F);
/// ```
pub fn boat_passenger_attachment(
    vehicle_height: f64,
    vehicle_yaw_degrees: f32,
    passenger_index: usize,
    passenger_count: usize,
    passenger_is_animal: bool,
    chest_boat: bool,
) -> [f64; 3] {
    let mut x_offset = boat_single_passenger_x_offset(chest_boat);
    if passenger_count > 1 {
        x_offset = if passenger_index == 0 { 0.2 } else { -0.6 };
        if passenger_is_animal {
            x_offset += 0.2;
        }
    }
    rotate_by_yaw(
        [0.0, boat_ride_height(vehicle_height), x_offset as f64],
        vehicle_yaw_degrees,
    )
}

/// MC `AbstractMinecart.getPassengerAttachmentPoint` — villagers and
/// wandering traders sit at the lowered attachment `(0, 0, 0)`; everything
/// else uses the registered minecart point `(0, 0.1875, 0)` (handled by
/// [`passenger_attachment_points`]).
pub const MINECART_LOWERED_PASSENGER_ATTACHMENT: [f64; 3] = [0.0, 0.0, 0.0];

/// MC `AbstractMinecart.getPassengerAttachmentPoint` dispatch.
pub fn minecart_passenger_attachment(entity_type: &str, passenger_is_villager_or_trader: bool) -> [f64; 3] {
    if passenger_is_villager_or_trader {
        MINECART_LOWERED_PASSENGER_ATTACHMENT
    } else {
        pick_attachment_point(
            passenger_attachment_points(entity_type)
                .unwrap_or(&[[0.0, 0.1875, 0.0]]),
            0,
        )
    }
}

/// Camel height from EntityType.java (`sized(1.7F, 2.375F)`).
pub const CAMEL_HEIGHT: f64 = 2.375;

/// MC `Camel.getPassengerAttachmentPoint`, static case (no sit/pose
/// transition animation, partial tick 1.0 — the riding position call always
/// passes `1.0F`):
///
/// - z offset: first passenger `0.5`, second `-0.7`, animals `+0.2` (only
///   when two passengers are present), then rotated by the camel's yaw;
/// - y offset: `getBodyAnchorAnimationYOffset(first, 0.0, dims, 1.0)` which,
///   without animation, reduces to `height - 0.375` (2.0 for an adult camel).
///
/// The sit/stand pose lerp (`isInPoseTransition` / `isCamelSitting`) is not
/// modeled — callers needing it should apply the animation term from
/// `Camel.getBodyAnchorAnimationYOffset` on top.
pub fn camel_passenger_attachment(
    vehicle_height: f64,
    vehicle_yaw_degrees: f32,
    passenger_index: usize,
    passenger_count: usize,
    passenger_is_animal: bool,
) -> [f64; 3] {
    let first = passenger_index == 0;
    let mut z_offset = 0.5f32;
    if passenger_count > 1 {
        if !first {
            z_offset = -0.7;
        }
        if passenger_is_animal {
            z_offset += 0.2;
        }
    }
    let y = vehicle_height - 0.375;
    rotate_by_yaw([0.0, y, z_offset as f64], vehicle_yaw_degrees)
}

/// MC `Strider.getPassengerAttachmentPoint` server side — the strider
/// registers no `passengerAttachments`, so it is the `AT_HEIGHT` fallback
/// `(0, height, 0)` = `(0, 1.7, 0)`; the client side only adds a walk-bob
/// term which is deliberately omitted (server-authoritative position).
pub const STRIDER_HEIGHT: f64 = 1.7;

pub fn strider_passenger_attachment(vehicle_yaw_degrees: f32) -> [f64; 3] {
    rotate_by_yaw(default_passenger_attachment(STRIDER_HEIGHT), vehicle_yaw_degrees)
}

/// MC `Entity.getPassengerRidingPosition(entity)` —
/// `position + getPassengerAttachmentPoint(entity, dimensions, 1.0)` rotated
/// by the vehicle yaw (the attachment helpers above already apply the yaw).
///
/// MC `Entity.positionRider(entity, MoveFunction)`:
/// `pos = ridingPosition - passenger.getVehicleAttachmentPoint(this)`, where
/// the vehicle attachment is rotated by the **passenger's** yaw.
pub fn position_rider(
    vehicle_pos: [f64; 3],
    rotated_riding_offset: [f64; 3],
    passenger_type: &str,
    passenger_yaw_degrees: f32,
) -> [f64; 3] {
    let attachment = rotate_by_yaw(vehicle_attachment_point(passenger_type), passenger_yaw_degrees);
    [
        vehicle_pos[0] + rotated_riding_offset[0] - attachment[0],
        vehicle_pos[1] + rotated_riding_offset[1] - attachment[1],
        vehicle_pos[2] + rotated_riding_offset[2] - attachment[2],
    ]
}

// ---------------------------------------------------------------------------
// Dismount — MC DismountHelper / Entity.getDismountLocationForPassenger
// ---------------------------------------------------------------------------

/// Horizontal compass directions — MC `Direction` (Y axis excluded; dismount
/// searches never use UP/DOWN as the motion direction axis).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HorizontalDirection {
    North,
    East,
    South,
    West,
}

impl HorizontalDirection {
    /// MC `Direction.getClockWise()` on the horizontal plane.
    pub fn clockwise(self) -> HorizontalDirection {
        match self {
            HorizontalDirection::North => HorizontalDirection::East,
            HorizontalDirection::East => HorizontalDirection::South,
            HorizontalDirection::South => HorizontalDirection::West,
            HorizontalDirection::West => HorizontalDirection::North,
        }
    }

    pub fn opposite(self) -> HorizontalDirection {
        match self {
            HorizontalDirection::North => HorizontalDirection::South,
            HorizontalDirection::South => HorizontalDirection::North,
            HorizontalDirection::East => HorizontalDirection::West,
            HorizontalDirection::West => HorizontalDirection::East,
        }
    }

    /// MC `Direction.getStepX/getStepZ`.
    pub fn step(self) -> (i32, i32) {
        match self {
            HorizontalDirection::North => (0, -1),
            HorizontalDirection::South => (0, 1),
            HorizontalDirection::West => (-1, 0),
            HorizontalDirection::East => (1, 0),
        }
    }
}

/// MC `DismountHelper.offsetsForDirection(Direction)` — the 8 candidate
/// offsets `{cw, ccw, back+cw, back+ccw, self+cw, self+ccw, back, self}`.
pub fn offsets_for_direction(direction: HorizontalDirection) -> [[i32; 2]; 8] {
    let cw = direction.clockwise();
    let ccw = cw.opposite();
    let back = direction.opposite();
    let (dx, dz) = direction.step();
    let (cwx, cwz) = cw.step();
    let (ccwx, ccwz) = ccw.step();
    let (bx, bz) = back.step();
    [
        [cwx, cwz],
        [ccwx, ccwz],
        [bx + cwx, bz + cwz],
        [bx + ccwx, bz + ccwz],
        [dx + cwx, dz + cwz],
        [dx + ccwx, dz + ccwz],
        [bx, bz],
        [dx, dz],
    ]
}

/// MC `DismountHelper.isBlockFloorValid(double)` —
/// `!Double.isInfinite(d) && d < 1.0`.
pub fn is_block_floor_valid(floor_height: f64) -> bool {
    !floor_height.is_infinite() && floor_height < 1.0
}

/// Collision queries needed by the dismount search. The orchestrator backs
/// this with the block world.
pub trait DismountCollision {
    /// MC `level.getBlockFloorHeight(nonClimbableShape(pos),
    /// nonClimbableShape(pos.below()))` — `Double.POSITIVE_INFINITY` when
    /// there is no floor within the two blocks.
    fn block_floor_height(&self, x: i32, y: i32, z: i32) -> f64;

    /// MC `entitytype.isBlockDangerous(state)` for the block at `pos`
    /// (cactus, sweet berry bush, ...).
    fn is_block_dangerous(&self, x: i32, y: i32, z: i32) -> bool;

    /// MC `getWorldBorder().isWithinBounds(aabb)`.
    fn within_world_border(&self, min_x: f64, min_z: f64, max_x: f64, max_z: f64) -> bool;

    /// MC `getBlockCollisions(null, aabb)` — true if any non-empty collision
    /// shape intersects the passenger box centered on `pos`.
    fn is_obstructed(&self, pos: [f64; 3], width: f64, height: f64) -> bool;

    /// MC `state.is(BlockTags.INVALID_SPAWN_INSIDE)` — player-only extra
    /// check at `pos` and `pos.above()`.
    fn is_invalid_spawn_inside(&self, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }
}

/// MC `DismountHelper.findSafeDismountLocation(EntityType, CollisionGetter,
/// BlockPos, boolean checkDangers)` transcribed step by step:
///
/// 1. `checkDangers && isBlockDangerous(pos)` → null
/// 2. floor height via non-climbable shapes; `!isBlockFloorValid` → null
/// 3. `checkDangers && floor <= 0 && isBlockDangerous(pos.below())` → null
/// 4. `vec3 = Vec3.upFromBottomCenterOf(pos, floor)` (center x/z, floor y)
/// 5. any block collision in the entity box → null
/// 6. player only: `INVALID_SPAWN_INSIDE` at pos or above → null
/// 7. world border check → null
pub fn find_safe_dismount_location<W: DismountCollision + ?Sized>(
    world: &W,
    pos: (i32, i32, i32),
    passenger_width: f64,
    passenger_height: f64,
    check_dangers: bool,
    is_player: bool,
) -> Option<[f64; 3]> {
    let (x, y, z) = pos;
    if check_dangers && world.is_block_dangerous(x, y, z) {
        return None;
    }
    let floor = world.block_floor_height(x, y, z);
    if !is_block_floor_valid(floor) {
        return None;
    }
    if check_dangers && floor <= 0.0 && world.is_block_dangerous(x, y - 1, z) {
        return None;
    }
    // MC Vec3.upFromBottomCenterOf(pos, floor) = lower corner + (0.5, floor, 0.5).
    let candidate = [x as f64 + 0.5, y as f64 + floor, z as f64 + 0.5];
    if world.is_obstructed(candidate, passenger_width, passenger_height) {
        return None;
    }
    if is_player
        && (world.is_invalid_spawn_inside(x, y, z) || world.is_invalid_spawn_inside(x, y + 1, z))
    {
        return None;
    }
    let half = passenger_width / 2.0;
    if !world.within_world_border(
        candidate[0] - half,
        candidate[2] - half,
        candidate[0] + half,
        candidate[2] + half,
    ) {
        return None;
    }
    Some(candidate)
}

/// Riding pose subset used by dismount searches — MC `Pose` restricted to
/// the poses that appear in `getDismountPoses` implementations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RidingPose {
    Standing,
    Crouching,
    Swimming,
}

/// MC `AbstractMinecart.POSE_DISMOUNT_HEIGHTS` — `STANDING: [0, 1, -1]`,
/// `CROUCHING: [0, 1, -1]`, `SWIMMING: [0, 1]`.
pub fn pose_dismount_heights(pose: RidingPose) -> &'static [i32] {
    match pose {
        RidingPose::Standing | RidingPose::Crouching => &[0, 1, -1],
        RidingPose::Swimming => &[0, 1],
    }
}

/// MC `LivingEntity.getDismountPoses` — `[STANDING]` for mobs.
pub const DEFAULT_DISMOUNT_POSES: [RidingPose; 1] = [RidingPose::Standing];
/// MC `Player.getDismountPoses` — `[STANDING, CROUCHING, SWIMMING]`.
pub const PLAYER_DISMOUNT_POSES: [RidingPose; 3] = [
    RidingPose::Standing,
    RidingPose::Crouching,
    RidingPose::Swimming,
];

/// Pose dimensions used by the dismount AABB check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseDimensions {
    pub width: f64,
    pub height: f64,
}

/// MC `AbstractMinecart.getDismountLocationForPassenger` core loop:
/// for each dismount pose, each height in `POSE_DISMOUNT_HEIGHTS`, each of
/// the 8 `offsetsForDirection` candidates, take the first block with a valid
/// floor whose AABB (width clamped to 1.0, `min(w,1)/2` half extent) is
/// dismountable (`canDismountTo` = no collisions + within world border).
///
/// Returns `Some(pos)` plus the pose MC would `setPose` to, or `None` when
/// the search failed (MC then falls back to the ceiling search /
/// `super.getDismountLocationForPassenger` = `(x, bb.maxY, z)` — see
/// [`default_dismount_location`]).
pub fn minecart_dismount_location<W: DismountCollision + ?Sized>(
    world: &W,
    vehicle_block_pos: (i32, i32, i32),
    motion_direction: HorizontalDirection,
    dismount_poses: &[RidingPose],
    dimensions_for_pose: impl Fn(RidingPose) -> PoseDimensions,
) -> Option<([f64; 3], RidingPose)> {
    let offsets = offsets_for_direction(motion_direction);
    let (bx, by, bz) = vehicle_block_pos;
    for &pose in dismount_poses {
        let dims = dimensions_for_pose(pose);
        // MC: float f = Math.min(entitydimensions.width(), 1.0F) / 2.0F
        let half = (dims.width.min(1.0)) / 2.0;
        for &dy in pose_dismount_heights(pose) {
            for [ox, oz] in offsets.iter().copied() {
                let (x, y, z) = (bx + ox, by + dy, bz + oz);
                let floor = world.block_floor_height(x, y, z);
                if !is_block_floor_valid(floor) {
                    continue;
                }
                // MC Vec3.upFromBottomCenterOf(blockpos, d0)
                let candidate = [x as f64 + 0.5, y as f64 + floor, z as f64 + 0.5];
                // MC canDismountTo: no block collisions in the pose AABB and
                // within the world border.
                if world.is_obstructed(candidate, half * 2.0, dims.height) {
                    continue;
                }
                if !world.within_world_border(
                    candidate[0] - half,
                    candidate[2] - half,
                    candidate[0] + half,
                    candidate[2] + half,
                ) {
                    continue;
                }
                return Some((candidate, pose));
            }
        }
    }
    None
}

/// MC `Entity.getDismountLocationForPassenger` default —
/// `new Vec3(this.getX(), this.getBoundingBox().maxY, this.getZ())`. Used by
/// vehicles with no special dismount logic and as the minecart fallback.
pub fn default_dismount_location(vehicle_pos: [f64; 3], vehicle_bb_max_y: f64) -> [f64; 3] {
    [vehicle_pos[0], vehicle_bb_max_y, vehicle_pos[2]]
}

/// MC `Entity.dismountTo(double, double, double)` is just
/// `teleportTo(x, y, z)` (snap + `teleportPassengers`); the interesting part
/// is computing the position, which the functions above do. This helper
/// documents that MC performs no further adjustment.
pub fn dismount_to(target: [f64; 3]) -> [f64; 3] {
    target
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// HashMap-backed graph for tests (mirrors the ECS world view).
    #[derive(Default)]
    struct TestWorld {
        vehicles: HashMap<EntityRef, Option<EntityRef>>,
        passengers: HashMap<EntityRef, Vec<EntityRef>>,
        cooldowns: HashMap<EntityRef, i32>,
        players: Vec<EntityRef>,
        shift: Vec<EntityRef>,
        max: HashMap<EntityRef, usize>,
        client_side: bool,
    }

    impl TestWorld {
        fn player(mut self, e: EntityRef) -> Self {
            self.players.push(e);
            self
        }
        fn with_max(mut self, e: EntityRef, n: usize) -> Self {
            self.max.insert(e, n);
            self
        }
    }

    impl RideGraph for TestWorld {
        fn vehicle_of(&self, e: EntityRef) -> Option<EntityRef> {
            self.vehicles.get(&e).copied().flatten()
        }
        fn passengers_of(&self, e: EntityRef) -> Vec<EntityRef> {
            self.passengers.get(&e).cloned().unwrap_or_default()
        }
        fn set_vehicle_of(&mut self, e: EntityRef, v: Option<EntityRef>) {
            self.vehicles.insert(e, v);
        }
        fn set_passengers_of(&mut self, e: EntityRef, p: Vec<EntityRef>) {
            self.passengers.insert(e, p);
        }
        fn boarding_cooldown_of(&self, e: EntityRef) -> i32 {
            self.cooldowns.get(&e).copied().unwrap_or(0)
        }
        fn set_boarding_cooldown(&mut self, e: EntityRef, c: i32) {
            self.cooldowns.insert(e, c);
        }
        fn is_shift_key_down(&self, e: EntityRef) -> bool {
            self.shift.contains(&e)
        }
        fn is_player(&self, e: EntityRef) -> bool {
            self.players.contains(&e)
        }
        fn is_client_side(&self) -> bool {
            self.client_side
        }
        fn max_passengers(&self, e: EntityRef) -> usize {
            self.max.get(&e).copied().unwrap_or(1)
        }
    }

    #[test]
    fn start_and_stop_riding_single_passenger() {
        let mut world = TestWorld::default();
        let (rider, boat) = (1, 2);
        assert!(start_riding(&mut world, rider, boat));
        assert!(is_passenger(&world, rider));
        assert!(is_vehicle(&world, boat));
        assert_eq!(get_first_passenger(&world, boat), Some(rider));
        assert_eq!(world.vehicle_of(rider), Some(boat));

        stop_riding(&mut world, rider);
        assert!(!is_passenger(&world, rider));
        assert!(!is_vehicle(&world, boat));
        // MC removePassenger sets boardingCooldown = 60.
        assert_eq!(world.boarding_cooldown_of(rider), BOARDING_COOLDOWN_AFTER_DISMOUNT);
    }

    #[test]
    fn boarding_cooldown_blocks_riding() {
        let mut world = TestWorld::default();
        let (rider, boat) = (1, 2);
        world.cooldowns.insert(rider, 60);
        assert!(!start_riding(&mut world, rider, boat)); // canRide false
        // Force bypasses the check (MC force flag).
        assert!(start_riding_with(&mut world, rider, boat, true));

        // Cooldown ticks down like Entity.tick.
        let mut cd = BoardingCooldown(2);
        cd.tick();
        assert_eq!(cd.0, 1);
        cd.tick();
        cd.tick();
        assert_eq!(cd.0, 0);
        assert!(cd.can_ride(false));
        assert!(!cd.can_ride(true)); // shift key held
    }

    #[test]
    fn capacity_limits_and_boat_two_passengers() {
        // Entity.canAddPassenger default: passengers.isEmpty() -> capacity 1.
        let mut world = TestWorld::default().with_max(2, 2); // boat: 2 seats
        let (a, b, c, boat) = (10, 11, 12, 2);
        assert!(start_riding(&mut world, a, boat));
        assert!(start_riding(&mut world, b, boat));
        assert!(!start_riding(&mut world, c, boat)); // full
        assert_eq!(world.passengers_of(boat), vec![a, b]);
    }

    #[test]
    fn start_riding_rejects_self_and_already_mounted_same() {
        let mut world = TestWorld::default();
        let (rider, boat) = (1, 2);
        assert!(start_riding(&mut world, rider, boat));
        assert!(!start_riding(&mut world, rider, boat)); // entity == this.vehicle
    }

    #[test]
    fn start_riding_rejects_cycle() {
        // boat rides horse, horse tries to ride boat -> cycle rejected.
        let mut world = TestWorld::default().with_max(2, 2).with_max(3, 2);
        let (boat, horse) = (2, 3);
        assert!(start_riding(&mut world, boat, horse));
        assert!(!start_riding_with(&mut world, horse, boat, true));
    }

    #[test]
    fn start_riding_switches_vehicle() {
        // MC: if (this.isPassenger()) this.stopRiding();
        let mut world = TestWorld::default();
        let (rider, boat, horse) = (1, 2, 3);
        assert!(start_riding(&mut world, rider, boat));
        // Rider just boarded: cooldown 0 until dismount; force not needed for
        // the switch because canRide still holds.
        assert!(start_riding(&mut world, rider, horse));
        assert_eq!(world.vehicle_of(rider), Some(horse));
        assert!(!is_vehicle(&world, boat));
        assert!(is_vehicle(&world, horse));
    }

    #[test]
    fn player_inserted_first_unless_first_already_player() {
        // MC addPassenger: server side, player boarding while first passenger
        // is not a player -> inserted at index 0.
        let mut world = TestWorld::default().player(5).with_max(2, 3);
        let (pig, player, other) = (2, 5, 4);
        assert!(start_riding(&mut world, other, pig));
        assert!(start_riding(&mut world, player, pig));
        assert_eq!(world.passengers_of(pig), vec![player, other]);

        // If the first passenger is already a player, append instead.
        let mut world = TestWorld::default().player(5).player(6).with_max(2, 3);
        let (player_a, player_b) = (5, 6);
        assert!(start_riding(&mut world, player_a, pig));
        assert!(start_riding(&mut world, player_b, pig));
        assert_eq!(world.passengers_of(pig), vec![player_a, player_b]);
    }

    #[test]
    fn root_vehicle_chain_of_three() {
        // player on boat on horse (stacked riding).
        let mut world = TestWorld::default().player(1).with_max(2, 2).with_max(3, 2);
        let (player, boat, horse) = (1, 2, 3);
        assert!(start_riding(&mut world, boat, horse));
        assert!(start_riding(&mut world, player, boat));

        assert_eq!(get_root_vehicle(&world, player), horse);
        assert_eq!(get_root_vehicle(&world, boat), horse);
        assert_eq!(get_root_vehicle(&world, horse), horse);

        assert!(is_passenger_of_same_vehicle(&world, player, boat));
        assert!(is_passenger_of_same_vehicle(&world, player, horse));
        // Unrelated entity has itself as root vehicle -> not same vehicle.
        assert!(!is_passenger_of_same_vehicle(&world, player, 99));

        // Indirect passenger queries from MC.
        assert!(has_indirect_passenger(&world, horse, player));
        assert!(has_indirect_passenger(&world, horse, boat));
        assert!(!has_indirect_passenger(&world, boat, horse));
        assert_eq!(indirect_passengers(&world, horse), vec![boat, player]);
        assert_eq!(
            self_and_passengers(&world, horse),
            vec![horse, boat, player]
        );
        assert_eq!(
            passengers_and_self(&world, horse),
            vec![player, boat, horse]
        );
        assert_eq!(count_player_passengers(&world, horse), 1);
        assert!(has_exactly_one_player_passenger(&world, horse));

        // getFirstPassenger at each level.
        assert_eq!(get_first_passenger(&world, horse), Some(boat));
        assert_eq!(get_first_passenger(&world, boat), Some(player));

        // ejectPassengers walks back-to-front and is non-recursive (MC):
        // the horse loses the boat, but the boat keeps its player.
        eject_passengers(&mut world, horse);
        assert!(!is_vehicle(&world, horse));
        assert!(is_vehicle(&world, boat)); // player still riding the boat
        assert!(!is_passenger(&world, boat)); // ...but the boat no longer rides
        assert_eq!(world.boarding_cooldown_of(boat), BOARDING_COOLDOWN_AFTER_DISMOUNT);
        eject_passengers(&mut world, boat);
        assert!(!is_vehicle(&world, boat));
        assert_eq!(world.boarding_cooldown_of(player), BOARDING_COOLDOWN_AFTER_DISMOUNT);
    }

    #[test]
    fn controlled_vehicle_requires_controlling_passenger() {
        let mut world = TestWorld::default();
        let (player, boat) = (1, 2);
        assert!(start_riding(&mut world, player, boat));
        // Boat is controlled by the player...
        let v = get_controlled_vehicle(&world, player, |vehicle| {
            (vehicle == boat).then_some(player)
        });
        assert_eq!(v, Some(boat));
        // ...but not when someone else controls it.
        let v = get_controlled_vehicle(&world, player, |_| Some(99));
        assert_eq!(v, None);
    }

    // ── Attachment offsets (values transcribed from MC sources) ──────────

    #[test]
    fn boat_offsets_match_abstract_boat() {
        // Boat height 0.5625 -> rideHeight = 0.1875 (Boat.rideHeight).
        let single = boat_passenger_attachment(BOAT_HEIGHT, 0.0, 0, 1, false, false);
        assert_eq!(single, [0.0, 0.1875, 0.0]);

        // Two passengers: index 0 -> x 0.2, index 1 -> x -0.6 (AbstractBoat).
        // MC builds the Vec3 from floats, so the offsets carry f32 rounding
        // ((double) f1 in the decompiled source) — asserted exactly below.
        let front = boat_passenger_attachment(BOAT_HEIGHT, 0.0, 0, 2, false, false);
        let back = boat_passenger_attachment(BOAT_HEIGHT, 0.0, 1, 2, false, false);
        assert_eq!(front, [0.0, 0.1875, 0.2f32 as f64]);
        assert_eq!(back, [0.0, 0.1875, -0.6f32 as f64]);

        // Animals get +0.2 x offset when there are two passengers (f32 math:
        // -0.6f + 0.2f = -0.40000004...).
        let back_animal = boat_passenger_attachment(BOAT_HEIGHT, 0.0, 1, 2, true, false);
        assert_eq!(back_animal[2], (-0.6f32 + 0.2f32) as f64);

        // Chest boat single passenger x offset = 0.15 (AbstractChestBoat).
        let chest = boat_passenger_attachment(BOAT_HEIGHT, 0.0, 0, 1, false, true);
        assert_eq!(chest, [0.0, 0.1875, 0.15f32 as f64]);

        // Yaw rotation: Vec3.yRot(-90deg) maps (0, y, 0.2) -> (-0.2, y, 0)
        // (x' = x*cos + z*sin, z' = z*cos - x*sin with angle -pi/2); MC's
        // f32 radian conversion leaves a ~8.7e-9 residual in the cross term.
        let rotated = boat_passenger_attachment(BOAT_HEIGHT, 90.0, 0, 2, false, false);
        assert!((rotated[0] - -(0.2f32 as f64)).abs() < 1e-9);
        assert_eq!(rotated[1], 0.1875);
        assert!(rotated[2].abs() < 1e-8);
    }

    #[test]
    fn minecart_and_mob_offsets_match_entity_type_table() {
        // All minecarts register passengerAttachments(0.1875F).
        for kind in [
            "minecart",
            "chest_minecart",
            "furnace_minecart",
            "hopper_minecart",
            "tnt_minecart",
            "spawner_minecart",
            "command_block_minecart",
        ] {
            assert_eq!(
                passenger_attachment_points(kind),
                Some(&[[0.0, 0.1875, 0.0]][..]),
                "{kind}"
            );
        }
        // Villagers ride lower (AbstractMinecart.LOWERED_PASSENGER_ATTACHMENT).
        assert_eq!(
            minecart_passenger_attachment("minecart", true),
            [0.0, 0.0, 0.0]
        );
        assert_eq!(
            minecart_passenger_attachment("minecart", false),
            [0.0, 0.1875, 0.0]
        );

        // Spot checks from EntityType.java registrations.
        assert_eq!(passenger_attachment_points("horse"), Some(&[[0.0, 1.44375, 0.0]][..]));
        assert_eq!(passenger_attachment_points("pig"), Some(&[[0.0, 0.86875, 0.0]][..]));
        assert_eq!(passenger_attachment_points("donkey"), Some(&[[0.0, 1.1125, 0.0]][..]));
        assert_eq!(passenger_attachment_points("llama"), Some(&[[0.0, 1.37, -0.3]][..]));
        assert_eq!(passenger_attachment_points("ravager"), Some(&[[0.0, 2.2625, -0.0625]][..]));
        // Strider/camel have no registered table entry.
        assert_eq!(passenger_attachment_points("strider"), None);
        assert_eq!(passenger_attachment_points("camel"), None);

        // Happy ghast uses all four points with getClamped semantics.
        let hg = passenger_attachment_points("happy_ghast").unwrap();
        assert_eq!(pick_attachment_point(hg, 0), [0.0, 4.0, 1.7]);
        assert_eq!(pick_attachment_point(hg, 3), [1.7, 4.0, 0.0]);
        assert_eq!(pick_attachment_point(hg, 99), [1.7, 4.0, 0.0]); // clamped
    }

    #[test]
    fn strider_and_camel_offsets() {
        // Strider: AT_HEIGHT fallback (0, 1.7, 0) rotated by yaw 0.
        assert_eq!(strider_passenger_attachment(0.0), [0.0, 1.7, 0.0]);

        // Camel static: y = height - 0.375 = 2.0, first passenger z = 0.5.
        assert_eq!(
            camel_passenger_attachment(CAMEL_HEIGHT, 0.0, 0, 1, false),
            [0.0, 2.0, 0.5]
        );
        // Second passenger z = -0.7; animal second passenger +0.2 -> -0.5.
        // (f32 offsets, as in Camel.getPassengerAttachmentPoint.)
        assert_eq!(
            camel_passenger_attachment(CAMEL_HEIGHT, 0.0, 1, 2, false),
            [0.0, 2.0, -0.7f32 as f64]
        );
        assert_eq!(
            camel_passenger_attachment(CAMEL_HEIGHT, 0.0, 1, 2, true)[2],
            (-0.7f32 + 0.2f32) as f64
        );
    }

    #[test]
    fn position_rider_subtracts_player_vehicle_attachment() {
        // Player riding a boat at origin, both yaw 0: riding offset 0.1875 up,
        // player vehicle attachment (0, 0.6, 0) subtracted (Avatar.java).
        let pos = position_rider([0.0, 64.0, 0.0], [0.0, 0.1875, 0.0], "player", 0.0);
        assert_eq!(pos, [0.0, 64.0 + 0.1875 - 0.6, 0.0]);
        // Non-player riders have a zero vehicle attachment.
        let pos = position_rider([0.0, 64.0, 0.0], [0.0, 0.1875, 0.0], "zombie", 0.0);
        assert_eq!(pos, [0.0, 64.1875, 0.0]);
    }

    // ── Dismount ──────────────────────────────────────────────────────────

    /// Flat-world collision stub: solid floor at y = 0..1 (floor height 0 at
    /// block y=1 means standing on block y=0), everything else air; optional
    /// danger/obstruction sets.
    struct FlatWorld {
        floor: f64,
        dangerous: Vec<(i32, i32, i32)>,
        obstructed: Vec<(i32, i32, i32)>,
    }

    impl DismountCollision for FlatWorld {
        fn block_floor_height(&self, _x: i32, y: i32, _z: i32) -> f64 {
            if y == 1 {
                self.floor // standing on the y=0 block below
            } else {
                f64::INFINITY // no floor within two blocks (MC returns +inf)
            }
        }
        fn is_block_dangerous(&self, x: i32, y: i32, z: i32) -> bool {
            self.dangerous.contains(&(x, y, z))
        }
        fn within_world_border(&self, _min_x: f64, _min_z: f64, _max_x: f64, _max_z: f64) -> bool {
            true
        }
        fn is_obstructed(&self, pos: [f64; 3], _w: f64, _h: f64) -> bool {
            self.obstructed.contains(&(
                pos[0].floor() as i32,
                pos[1].floor() as i32,
                pos[2].floor() as i32,
            ))
        }
    }

    #[test]
    fn offsets_for_direction_matches_dismount_helper() {
        // MC: {cw, ccw, back+cw, back+ccw, self+cw, self+ccw, back, self}
        let north = offsets_for_direction(HorizontalDirection::North);
        assert_eq!(
            north,
            [
                [1, 0],    // east (clockwise of north)
                [-1, 0],   // west
                [1, 1],    // south + east
                [-1, 1],   // south + west
                [1, -1],   // north + east
                [-1, -1],  // north + west
                [0, 1],    // south
                [0, -1],   // north
            ]
        );
    }

    #[test]
    fn block_floor_validity() {
        assert!(is_block_floor_valid(0.0));
        assert!(is_block_floor_valid(0.5));
        assert!(!is_block_floor_valid(1.0)); // MC: d < 1.0
        assert!(!is_block_floor_valid(f64::INFINITY));
        assert!(!is_block_floor_valid(f64::NEG_INFINITY));
    }

    #[test]
    fn find_safe_dismount_location_gates() {
        let world = FlatWorld {
            floor: 0.0,
            dangerous: vec![],
            obstructed: vec![],
        };
        let pos = find_safe_dismount_location(&world, (3, 1, 5), 0.6, 1.8, false, false);
        // Vec3.upFromBottomCenterOf((3,1,5), 0.0) = (3.5, 1.0, 5.5)
        assert_eq!(pos, Some([3.5, 1.0, 5.5]));

        // Dangerous block at the position rejects when checkDangers.
        let world = FlatWorld {
            floor: 0.0,
            dangerous: vec![(3, 1, 5)],
            obstructed: vec![],
        };
        assert_eq!(
            find_safe_dismount_location(&world, (3, 1, 5), 0.6, 1.8, true, false),
            None
        );
        // Same world, checkDangers=false -> accepted.
        assert_eq!(
            find_safe_dismount_location(&world, (3, 1, 5), 0.6, 1.8, false, false),
            Some([3.5, 1.0, 5.5])
        );

        // Obstruction at the candidate position rejects.
        let world = FlatWorld {
            floor: 0.0,
            dangerous: vec![],
            obstructed: vec![(3, 1, 5)],
        };
        assert_eq!(
            find_safe_dismount_location(&world, (3, 1, 5), 0.6, 1.8, false, false),
            None
        );

        // No floor (infinity) rejects.
        let world = FlatWorld {
            floor: f64::INFINITY,
            dangerous: vec![],
            obstructed: vec![],
        };
        assert_eq!(
            find_safe_dismount_location(&world, (3, 1, 5), 0.6, 1.8, false, false),
            None
        );
    }

    #[test]
    fn minecart_dismount_searches_offsets_in_mc_order() {
        // Floor everywhere at y=1; obstruct the first candidate (east of the
        // cart) so the search falls through to the second (west).
        let world = FlatWorld {
            floor: 0.0,
            dangerous: vec![],
            obstructed: vec![(4, 1, 3)], // east of (3, ?, 3)
        };
        let result = minecart_dismount_location(
            &world,
            (3, 1, 3),
            HorizontalDirection::North,
            &DEFAULT_DISMOUNT_POSES,
            |_pose| PoseDimensions { width: 0.6, height: 1.8 },
        );
        let (pos, pose) = result.unwrap();
        assert_eq!(pose, RidingPose::Standing);
        // Second offset for north-facing motion is west: (2, 1, 3).
        assert_eq!(pos, [2.5, 1.0, 3.5]);
    }

    #[test]
    fn minecart_dismount_fallback_is_default_location() {
        // No valid floor anywhere -> None; MC falls back to bb.maxY position.
        let world = FlatWorld {
            floor: f64::INFINITY,
            dangerous: vec![],
            obstructed: vec![],
        };
        assert_eq!(
            minecart_dismount_location(
                &world,
                (3, 1, 3),
                HorizontalDirection::North,
                &PLAYER_DISMOUNT_POSES,
                |pose| match pose {
                    RidingPose::Standing => PoseDimensions { width: 0.6, height: 1.8 },
                    RidingPose::Crouching => PoseDimensions { width: 0.6, height: 1.5 },
                    RidingPose::Swimming => PoseDimensions { width: 0.6, height: 0.6 },
                },
            ),
            None
        );
        // MC Entity.getDismountLocationForPassenger default.
        assert_eq!(
            default_dismount_location([10.5, 64.0, -3.25], 64.7),
            [10.5, 64.7, -3.25]
        );
        // dismountTo is a pure teleport in MC.
        assert_eq!(dismount_to([1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn vehicle_attachment_points() {
        assert_eq!(vehicle_attachment_point("player"), PLAYER_VEHICLE_ATTACHMENT);
        assert_eq!(vehicle_attachment_point("mannequin"), PLAYER_VEHICLE_ATTACHMENT);
        assert_eq!(vehicle_attachment_point("cow"), DEFAULT_VEHICLE_ATTACHMENT);
    }

    #[test]
    fn riding_components_implement_serde() {
        // Compile-time proof of the serde derives (this crate has no serde
        // data-format dependency; entity refs are plain u64 so any format
        // works).
        fn assert_serde<T: serde::Serialize + serde::de::DeserializeOwned>() {}
        assert_serde::<Passengers>();
        assert_serde::<VehicleRef>();
        assert_serde::<BoardingCooldown>();
        assert_serde::<RidingPose>();
        assert_serde::<HorizontalDirection>();
        assert_serde::<SteeringBoost>();
    }

    #[test]
    fn steering_boost_matches_item_based_steering() {
        // MC boost(): fails while boosting; boostTime starts at 0.
        let mut s = SteeringBoost::default();
        assert_eq!(s.boost_factor(), 1.0);
        assert!(s.boost(340));
        assert_eq!(s.boost_time, 0);
        assert_eq!(s.boost_time_total, 340);
        assert!(!s.boost(999)); // already boosting

        // Mid-boost factor uses f32 sin: 1 + 1.15*sin(pi*170/340) = 2.15.
        s.boost_time = 170;
        assert!((s.boost_factor() - 2.15).abs() < 1e-6);

        // tickBoost: post-increment compare — ends when old boostTime > total.
        let mut s = SteeringBoost {
            boosting: true,
            boost_time: 340,
            boost_time_total: 340,
        };
        s.tick_boost(); // old 340 > 340? no
        assert!(s.boosting);
        assert_eq!(s.boost_time, 341);
        s.tick_boost(); // old 341 > 340 → stop
        assert!(!s.boosting);
        assert_eq!(s.boost_time, 342);

        // Bounds transcribed from ItemBasedSteering constants.
        assert_eq!(SteeringBoost::MIN_BOOST_TIME, 140);
        assert_eq!(SteeringBoost::MAX_BOOST_TIME, 700);
    }
}
