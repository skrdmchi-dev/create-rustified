//! `BacktankBlock`, `BacktankBlockEntity`, `BacktankItem` and `BacktankUtil`: a tank of air, filled by
//! rotation, worn on the back.
//!
//! From physblock (MIT, see THIRD_PARTY_NOTICES.md), connected to this mod.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use mod_api::*;

use crate::engine::kinetics::{Axis, Pos};
use crate::engine::placement::Direction as Dir;
use crate::observers::id_of;
use crate::ported::{DVec3, own};
use crate::{dims, state};

#[path = "backtank_air.rs"]
mod air;

// `CEquipment`
const AIR_IN_BACKTANK: i32 = 900;
const ENCHANTED_CAPACITY: i32 = 300;
/// `maxExtendoGripActions`, `maxPotatoCannonShots`
pub const GRIP_USES: i32 = 1000;
pub const CANNON_USES: i32 = 200;

pub(crate) const AIR: &str = air::ORIGINAL;
pub(crate) const LEGACY_AIR: &str = air::OLD;
const SOURCES: &str = "create:pressurized_air_sources";
const ARMOR: [EquipmentSlot; 4] = [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head];

fn int(tag: &Tag) -> Option<i32> {
    match tag {
        Tag::Int(v) => Some(*v),
        Tag::Short(v) => Some(*v as i32),
        Tag::Byte(v) => Some(*v as i32),
        Tag::Long(v) => Some(*v as i32),
        _ => None,
    }
}

pub(crate) fn in_sources(host: &dyn mod_api::Host, stack: &ItemStack) -> bool {
    let Ok(id) = mod_api::Identifier::parse(SOURCES) else { return false };
    host.tags().key(&id).and_then(|t| host.tags().is_in_tag(stack.item(), t)).unwrap_or(false)
}

fn capacity_level(stack: &ItemStack) -> i32 {
    let Some(Tag::Compound(e)) = own(stack, "minecraft:enchantments") else { return 0 };
    let levels = e.iter().find(|(k, _)| k.to_string_lossy() == "levels").map(|(_, v)| v.clone());
    let src = match levels {
        Some(Tag::Compound(l)) => l,
        _ => e,
    };
    src.iter().find(|(k, _)| k.to_string_lossy() == "create:capacity").and_then(|(_, v)| int(v)).unwrap_or(0)
}

/// `BacktankUtil.maxAir(ItemStack)`.
pub(crate) fn max_air(stack: &ItemStack) -> i32 {
    AIR_IN_BACKTANK + ENCHANTED_CAPACITY * capacity_level(stack)
}

/// `BacktankUtil.getAir`.
pub(crate) fn get_air(stack: &ItemStack) -> i32 {
    air::read_stack(stack).unwrap_or(0).min(max_air(stack))
}

pub(crate) fn all_with_air(host: &dyn mod_api::Host, living: LivingRef) -> Vec<(EquipmentSlot, ItemStack)> {
    let mut all: Vec<_> = ARMOR
        .into_iter()
        .filter_map(|slot| living.equipment(host, slot).map(|s| (slot, s)))
        .filter(|(_, s)| in_sources(host, s) && get_air(s) > 0)
        .collect();
    all.sort_by_key(|(_, s)| get_air(s));
    all
}

/// A player (including a LAN guest) must use the player journal path. Native
/// `ItemPlace::Equipment` journals mobs/stands, not a player or the Ender Dragon.
fn armor_place(player: PlayerRef, slot: EquipmentSlot) -> Option<ItemPlace> {
    let slot = match slot {
        EquipmentSlot::Feet => 100,
        EquipmentSlot::Legs => 101,
        EquipmentSlot::Chest => 102,
        EquipmentSlot::Head => 103,
        _ => return None,
    };
    Some(ItemPlace::PlayerSlot {
        player: player.uuid(),
        slot,
    })
}

/// Compare the full saved snapshot, not just vanilla stack equality: the latter is
/// intentionally blind to Horizon's persisted stack/child identities.
fn edit_air(host: &mut dyn ServerHost, place: &ItemPlace, expected: &ItemStack, debit: i32) -> Option<(i32, i32, i32)> {
    if debit <= 0 || host.transaction_lifecycle() != mod_api::TransactionLifecycle::None {
        return None;
    }
    let before = expected.to_saved_nbt(host)?;
    let max = max_air(expected);
    let left = air::read_stack(expected)?.min(max);
    if left <= 0 {
        return None;
    }
    let new_air = left.saturating_sub(debit).max(0);
    let mut receipt = expected.clone();
    if !air::store(&mut receipt, new_air) {
        return None;
    }
    let after = receipt.to_saved_nbt(host)?;
    host.transaction(|h, tx| {
        let live = place.stack(h).ok_or(())?;
        if live.to_saved_nbt(h).as_ref() != Some(&before) {
            return Err(());
        }
        // Edit the live copy supplied by the host; do not swap equipment or recreate its stack.
        if !place.edit(h, tx, |live| {
            let _ = air::store(live, new_air);
        }) {
            return Err(());
        }
        let live = place.stack(h).ok_or(())?;
        if live.to_saved_nbt(h).as_ref() != Some(&after) {
            return Err(());
        }
        Ok((left, new_air, max))
    })
    .ok()
}

pub(crate) fn consume_air(
    host: &mut dyn ServerHost,
    player: Option<PlayerRef>,
    living: LivingRef,
    slot: EquipmentSlot,
    stack: ItemStack,
    debit: i32,
) -> bool {
    let place = if let Some(player) = player {
        if player.entity() != living.entity() || host.player(player.uuid()) != Some(player) {
            return false;
        }
        let Some(place) = armor_place(player, slot) else {
            return false;
        };
        place
    } else {
        if !ARMOR.contains(&slot) {
            return false;
        }
        let Some(kind) = living.entity().kind(host) else {
            return false;
        };
        // The dragon is handled separately in game's editor but is not in the native journal.
        let id = kind.id(host);
        if id.is_empty() || matches!(&*id, "minecraft:player" | "minecraft:ender_dragon") {
            return false;
        }
        ItemPlace::Equipment {
            entity: living.id(),
            slot,
        }
    };
    let Some((left, new_air, max)) = edit_air(host, &place, &stack, debit) else {
        return false;
    };
    if let Some(player) = player {
        send_warning(host, player, left as f32, new_air as f32, max as f32 / 10.0);
        send_warning(host, player, left as f32, new_air as f32, 1.0);
    }
    true
}

fn send_warning(host: &mut dyn ServerHost, player: PlayerRef, air: f32, new_air: f32, threshold: f32) {
    if new_air > threshold || air <= threshold {
        return;
    }
    let depleted = threshold == 1.0;
    let ent = player.entity();
    if let (Some(level), Some(pos)) = (ent.level(&*host), ent.position(&*host)) {
        let at = [pos[0].floor() + 0.5, pos[1].floor() + 0.5, pos[2].floor() + 0.5];
        let _ = level.play_sound(host, "create:deny", at, mod_api::SoundSource::Players, 1.0, 1.25 * 0.5);
        let _ = level.play_sound(host, "create:steam", at, mod_api::SoundSource::Neutral, 0.5, 0.5);
    }
    let who = crate::ported::uuid_text(player.uuid());
    let (color, key) = if depleted { ("red", "create.backtank.depleted") } else { ("gold", "create.backtank.low") };
    let cmds = [
        format!("title {who} times 10 40 10"),
        format!("title {who} subtitle [{{\"text\":\"\u{26A0} \",\"color\":\"{color}\"}},{{\"translate\":\"{key}\",\"color\":\"gray\"}}]"),
        format!("title {who} title \"\""),
    ];
    for c in cmds {
        let _ = host.commands().run_command(&c);
    }
}

pub(crate) fn can_absorb_damage(host: &mut dyn ServerHost, player: PlayerRef, uses_per_tank: i32) -> bool {
    if uses_per_tank == 0 {
        return true;
    }
    if player.is_creative(&*host) == Some(true) {
        return true;
    }
    let living = LivingRef::new(player.entity());
    let mut tanks = all_with_air(&*host, living);
    if tanks.is_empty() {
        return false;
    }
    let cost = (AIR_IN_BACKTANK / uses_per_tank).max(1);
    let (slot, stack) = tanks.remove(0);
    consume_air(host, Some(player), living, slot, stack, cost)
}

pub(crate) fn tank_bar(stack: &ItemStack) -> (i32, u32) {
    let raw = air::read_stack(stack).unwrap_or(0);
    let width = (13.0 * (raw as f32 / max_air(stack) as f32).clamp(0.0, 1.0)).round() as i32;
    (width, 0xEFEFEF)
}

pub(crate) fn tool_bar(host: &dyn mod_api::ClientHost, stack: &ItemStack, uses_per_tank: i32, vanilla: Option<(i32, u32)>) -> Option<(i32, u32)> {
    if uses_per_tank == 0 {
        return None;
    }
    let player = host.local_player()?;
    let tanks = all_with_air(host, LivingRef::new(player.entity()));
    if tanks.is_empty() {
        return vanilla;
    }
    let _ = stack;
    if tanks.len() == 1 {
        return Some(tank_bar(&tanks[0].1));
    }
    let sum: i32 = tanks.iter().map(|(_, s)| tank_bar(s).0).sum();
    Some(((sum as f32 / tanks.len() as f32).round() as i32, tank_bar(&tanks[0].1).1))
}

// ---------------------------------------------------------------------------------------------
// The block
// ---------------------------------------------------------------------------------------------

pub const COPPER: &str = "create:copper_backtank";
pub const NETHERITE: &str = "create:netherite_backtank";
/// The shaft and the cogs of each.
pub const MODELS: [&str; 4] = [
    "create:block/copper_backtank/block_shaft_input",
    "create:block/copper_backtank/block_cogs",
    "create:block/netherite_backtank/block_shaft_input",
    "create:block/netherite_backtank/block_cogs",
];

/// The block and the item have the same name.
pub fn is_tank(id: &str) -> bool {
    id == COPPER || id == NETHERITE
}

fn max_of(capacity: i32) -> i32 {
    AIR_IN_BACKTANK + ENCHANTED_CAPACITY * capacity
}

/// `ComparatorUtil.fractionToRedstoneLevel`
fn redstone_level(air: i32, capacity: i32) -> i32 {
    let part = f64::from(air) / f64::from(max_of(capacity));
    (part * 14.0 + if part > 0.0 { 1.0 } else { 0.0 }).clamp(0.0, 15.0).floor() as i32
}

/// Ticks from one gulp of air to the next, less one.
fn pause(speed: f32) -> i32 {
    ((128.0 - speed.abs() / 5.0) as i32 - 108).clamp(0, 20)
}

fn gulp(speed: f32) -> i32 {
    ((speed.abs() as i32 - 100) / 20).clamp(1, 5)
}

/// What the server remembers of a placed tank between ticks.
#[derive(Default)]
struct Running {
    signal: i32,
    timer: i32,
    turned: bool,
}

static RUNNING: dims::PerLevel<BTreeMap<Pos, Running>> =
    dims::PerLevel::new([const { Mutex::new(BTreeMap::new()) }; dims::SLOTS]);

fn running<R>(f: impl FnOnce(&mut BTreeMap<Pos, Running>) -> R) -> R {
    f(&mut RUNNING.here().lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn forget_world() {
    dims::each(|| running(BTreeMap::clear));
    dims::each(|| CLIENT.here().lock().unwrap_or_else(|e| e.into_inner()).clear());
}

fn number(c: &Compound, key: &str) -> i32 {
    c.get(&key.into()).and_then(int).unwrap_or(0)
}

fn components(c: &Compound) -> Compound {
    match c.get(&"Components".into()) {
        Some(Tag::Compound(of)) => of.clone(),
        _ => Compound::new(),
    }
}

fn speed_at(pos: Pos) -> f32 {
    state().lock().ok().and_then(|st| st.kinetics.nodes.get(&pos).map(|n| n.rpm)).unwrap_or(0.0)
}

fn wet(text: &str) -> bool {
    text.contains("waterlogged=true")
}

/// `BacktankBlock.setPlacedBy`
fn placed(host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
    let _in = dims::at(&*host);
    let Some(text) = host.block_state_string(event.state) else { return };
    if !is_tank(id_of(&text)) {
        return;
    }
    let dim = host.dimension().to_owned();
    let Some(level) = host.level(&dim) else { return };
    let (air, capacity) = (air::read_stack(event.stack).unwrap_or(0), capacity_level(event.stack));
    let mut patch = event.stack.components().map(|c| c.as_nbt().clone()).unwrap_or_default();
    if let Some(damage) = event.stack.damage_component().and_then(|n| i32::try_from(n).ok()) {
        patch.insert("minecraft:damage".into(), Tag::Int(damage));
    }
    let mut data = Compound::new();
    data.insert("Air".into(), Tag::Int(air));
    data.insert("CapacityEnchantment".into(), Tag::Int(capacity));
    data.insert("Components".into(), Tag::Compound(patch));
    running(|r| r.insert(event.pos, Running { signal: redstone_level(air, capacity), ..Running::default() }));
    if let Some(entity) = host.block_entity(level, event.pos) {
        let _ = entity.merge_data(host, data);
    }
}

/// `BacktankBlockEntity.tick`, on the server.
fn tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, text: &str, entity: BlockEntityRef) {
    let speed = speed_at(pos);
    let known = running(|r| r.contains_key(&pos));
    if known && speed == 0.0 {
        running(|r| r.entry(pos).or_default().turned = false);
        return;
    }
    let Some(mut data) = entity.data(&*host) else { return };
    let (air, capacity) = (number(&data, "Air"), number(&data, "CapacityEnchantment"));
    if !known {
        running(|r| r.insert(pos, Running { signal: redstone_level(air, capacity), ..Running::default() }));
    }
    if speed == 0.0 {
        return;
    }
    // `onSpeedChanged`
    if !running(|r| std::mem::replace(&mut r.entry(pos).or_default().turned, true)) {
        if let Ok(mut st) = state().lock() {
            crate::advancements::award(&mut st, pos, "backtank");
        }
    }
    if wet(text) {
        return;
    }
    let waits = running(|r| {
        let timer = &mut r.entry(pos).or_default().timer;
        let waits = *timer > 0;
        *timer -= i32::from(waits);
        waits
    });
    let max = max_of(capacity);
    if waits || air == max {
        return;
    }
    let air = max.min(air + gulp(speed));
    data.insert("Air".into(), Tag::Int(air));
    let _ = entity.replace_data(host, data);
    let signal = redstone_level(air, capacity);
    let was = running(|r| {
        let of = r.entry(pos).or_default();
        of.timer = pause(speed);
        std::mem::replace(&mut of.signal, signal)
    });
    if was != signal {
        if let Some(id) = level.block_state(&*host, pos) {
            let _ = level.update_neighbors(host, pos, id, NeighbourUpdate::OutputSignal);
        }
    }
}

/// The air each tank had, and the ticks to its next puff, on the client.
static CLIENT: dims::PerLevel<BTreeMap<Pos, (i32, i32)>> =
    dims::PerLevel::new([const { Mutex::new(BTreeMap::new()) }; dims::SLOTS]);
static SPIT: OnceLock<ParticleKey> = OnceLock::new();

fn client_tick(host: &mut dyn ClientHost, pos: Pos, text: &str, data: &Compound) {
    let (air, max) = (number(data, "Air"), max_of(number(data, "CapacityEnchantment")));
    let speed = speed_at(pos);
    let turns = speed != 0.0 && !wet(text);
    let (was, puffs) = {
        let mut tanks = CLIENT.here().lock().unwrap_or_else(|e| e.into_inner());
        let of = tanks.entry(pos).or_insert((air, 0));
        let was = std::mem::replace(&mut of.0, air);
        let puffs = turns && of.1 <= 0;
        if puffs {
            of.1 = pause(speed);
        } else if turns {
            of.1 -= 1;
        }
        (was, puffs)
    };
    let middle = DVec3::from_array(pos.map(|v| f64::from(v) + 0.5));
    if was != 0 && was != air && air == max {
        filled(host, middle);
    }
    if puffs && air != max {
        let from = crate::potato::offset_randomly(middle, 0.65);
        crate::chute_hooks::puff(host, from.to_array(), (middle - from).to_array(), 1.0, 0.05);
    }
}

/// `playFilledEffect`
fn filled(host: &mut dyn ClientHost, middle: DVec3) {
    let sound = SoundPlay::at("create:confirm", SoundSource::Blocks, middle.to_array()).with_volume(0.4).with_pitch(1.0);
    let _ = host.play_local_sound(&sound, 0);
    let Some(&spit) = SPIT.get() else { return };
    for degrees in (0..360).step_by(10) {
        let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
        let motion = DVec3::new(0.25 * cos, 0.1, -0.25 * sin);
        let from = middle + motion.normalize_or_zero() * 0.25;
        host.add_particle(&ParticleOptions::simple(spit), from.to_array(), motion.to_array());
    }
}

/// `BacktankBlock.useItemOn`: an empty hand puts the tank on.
fn takes(host: &dyn Host, living: LivingRef, text: &str) -> bool {
    let block_in_hand = living.equipment(host, EquipmentSlot::MainHand).filter(|s| s.count() > 0).is_some_and(|s| {
        let id = s.item().id(host);
        host.item_block(s.item()).is_some() && !is_tank(&id)
    });
    is_tank(id_of(text))
        && living.entity().is_shift_key_down(host) != Some(true)
        && !block_in_hand
        && living.equipment(host, EquipmentSlot::Chest).is_none_or(|s| s.count() == 0)
}

pub fn click_client(host: &dyn ClientHost, text: &str) -> bool {
    host.local_player().is_some_and(|p| takes(host, LivingRef::new(p.entity()), text))
}

pub fn click_server(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, text: &str, player: u128) -> bool {
    let Some(player) = host.player(player) else { return false };
    let living = LivingRef::new(player.entity());
    if !takes(&*host, living, text) {
        return false;
    }
    let data = host.block_entity(level, pos).and_then(|b| b.data(&*host)).unwrap_or_default();
    let Some(mut stack) = crate::ported::stack_of(&*host, id_of(text), 1) else { return false };
    if !air::restore(&mut stack, &components(&data), number(&data, "Air")) {
        return false;
    }
    let middle = pos.map(|v| f64::from(v) + 0.5);
    let _ = level.play_sound(host, "minecraft:entity.item.pickup", middle, SoundSource::Players, 0.75, 1.0);
    let _ = living.set_equipment(host, EquipmentSlot::Chest, Some(stack));
    let _ = level.destroy_block(host, pos, false, None, false);
    running(|r| r.remove(&pos));
    true
}

/// `BacktankBlock.getDrops`: what falls keeps its air, enchantments and name.
pub fn loot(host: &mut dyn ServerHost, event: &mut LootDropsEvent<'_>) {
    let Some((pos, block)) = event.context.block else { return };
    if !host.block_state_string(block).is_some_and(|s| is_tank(id_of(&s))) {
        return;
    }
    let Some(level) = host.level(event.context.dimension) else { return };
    let Some(data) = host.block_entity(level, pos).and_then(|b| b.data(&*host)) else { return };
    for item in event.drops.iter_mut() {
        if is_tank(&item.item().id(&*host)) {
            let _ = air::restore(item, &components(&data), number(&data, "Air"));
        }
    }
}

/// The shaft and the cogs. On the back of a wearer they turn on their own.
pub fn draw_part(draw: &mut dyn BlockEntityDrawContext, id: &str) {
    if let Some(model) = crate::ported::model_ref(id) {
        let _ = draw.terrain_model_colored(model, TerrainModelOptions::default(), 0xFFFF_FFFF);
    }
}

struct TankBlock;

impl BlockPart for TankBlock {
    fn block_subscribed(&self) -> &'static [Option<HookId>] {
        &[Some(HookId::HasAnalogOutput), Some(HookId::AnalogOutput)]
    }

    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, _: &dyn LevelHost, event: &mut AnalogOutputEvent) {
        let _in = dims::enter(event.dimension);
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        event.output = running(|r| r.get(&pos).map_or(0, |of| of.signal));
    }
}

impl BlockEntityPart for TankBlock {
    fn block_entity_subscribed(&self) -> &'static [Option<HookId>] {
        &[
            Some(HookId::BlockEntity),
            Some(HookId::BlockEntityTicks),
            Some(HookId::BlockEntityTickPost),
            Some(HookId::BlockEntityClientTicks),
            Some(HookId::BlockEntityClientTick),
            Some(HookId::BlockEntityUpdateTag),
            Some(HookId::BlockEntitySubmit),
        ]
    }

    fn block_entity(&self, _: LevelSide, _: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks |= is_tank(event.block);
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, event: &mut BlockEntityClientTicksEvent<'_>) {
        event.ticks |= is_tank(event.block);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let all = event.entity.data_view().nbt();
        let mut shown = Compound::new();
        for key in ["Air", "CapacityEnchantment"] {
            shown.insert(key.into(), Tag::Int(number(all, key)));
        }
        Some(shown)
    }

    fn block_entity_tick_post(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickPostEvent<'_>) {
        let entity = event.entity;
        let (Some(level), Some(pos)) = (entity.level(&*host), entity.position(&*host)) else { return };
        let _in = dims::at(&*host);
        let Some(text) = level.block_state(&*host, pos).and_then(|s| host.block_state_string(s)) else { return };
        if is_tank(id_of(&text)) {
            tick(host, level, pos, &text, entity);
        }
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, event: &mut BlockEntityClientTickEvent<'_>) {
        let _in = dims::at(&*host);
        let Some(text) = host.block_state_string(event.state) else { return };
        client_tick(host, event.pos, &text, event.entity.data_view().nbt());
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let Some(text) = host.block_state_string(event.state) else { return };
        let _in = dims::at(host);
        let speed = speed_at(event.pos);
        let facing = crate::gearshifts::prop(&text, "facing").and_then(crate::observers::dir).unwrap_or(Dir::North);
        let [_, _, shaft, cogs] = if id_of(&text) == NETHERITE {
            ["", "", MODELS[2], MODELS[3]]
        } else {
            ["", "", MODELS[0], MODELS[1]]
        };
        let draw = &mut *event.draw;
        let time = draw.game_time() as f64 + f64::from(draw.partial());
        let turn = crate::engine::visual::angle(time, speed, crate::engine::visual::rotation_offset(event.pos, Axis::Y, false));
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], turn, [0.5; 3]);
        draw_part(draw, shaft);
        draw.pop();
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], 180.0 + crate::funnels::horizontal_angle(facing), [0.5; 3]);
        let turn = (f64::from(speed) / 4.0 * time % 360.0) as f32;
        draw.rotate_about([1.0, 0.0, 0.0], turn, [0.5, 6.5 / 16.0, 11.0 / 16.0]);
        draw_part(draw, cogs);
        draw.pop();
    }
}

struct TankItem;

#[mod_api::horizon_part]
impl ItemPart for TankItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        placed(host, event);
    }

    fn item_bar(&self, _: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        *event.bar = Some(tank_bar(event.stack));
    }
}

pub fn register(registrar: &mut dyn Registrar) {
    let kind = registrar.block_entity_type(COPPER).blocks(&[COPPER, NETHERITE]).build();
    let _ = registrar.block_entity_part(&kind, TankBlock);
    let part: Arc<dyn BlockPart> = Arc::new(TankBlock);
    for id in [COPPER, NETHERITE] {
        let block = registrar.block_key(id);
        registrar.attach_block_part(block, "create_backtank", Arc::clone(&part));
        let item = registrar.item_key(id);
        registrar.item_part(item, TankItem);
    }
    let _ = SPIT.set(registrar.particle_key("minecraft:spit"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faster_shafts_fill_the_tank_sooner() {
        assert_eq!((pause(16.0), gulp(16.0)), (16, 1));
        assert_eq!((pause(-256.0), gulp(-256.0)), (0, 5));
        assert_eq!((pause(128.0), gulp(128.0)), (0, 1));
    }

    #[test]
    fn comparators_read_the_air() {
        assert_eq!(redstone_level(0, 0), 0);
        assert_eq!(redstone_level(1, 0), 1);
        assert_eq!(redstone_level(900, 0), 15);
        assert_eq!(redstone_level(900, 3), 8);
    }
}
