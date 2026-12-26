//! Small things the code taken over from physblock (MIT, see THIRD_PARTY_NOTICES.md) needs.
use std::collections::HashMap;
use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use mod_api::{Component, Compound, EntityRef, Host, Identifier, ItemStack, ModelRef, ServerHost, Tag};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DVec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl DVec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn from_array([x, y, z]: [f64; 3]) -> Self {
        Self { x, y, z }
    }

    pub fn to_array(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }

    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const Y: Self = Self::new(0.0, 1.0, 0.0);

    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    pub fn length_squared(self) -> f64 {
        self.dot(self)
    }

    pub fn length(self) -> f64 {
        self.length_squared().sqrt()
    }

    pub fn normalize_or_zero(self) -> Self {
        let length = self.length();
        if length > 1.0e-12 { self / length } else { Self::ZERO }
    }

    pub fn lerp(self, to: Self, by: f64) -> Self {
        self + (to - self) * by
    }

    pub fn floor(self) -> Self {
        Self::new(self.x.floor(), self.y.floor(), self.z.floor())
    }

    pub fn as_ivec3(self) -> IVec3 {
        IVec3::new(self.x as i32, self.y as i32, self.z as i32)
    }

    pub fn distance(self, to: Self) -> f64 {
        let d = self - to;
        (d.x * d.x + d.y * d.y + d.z * d.z).sqrt()
    }
}

impl Add for DVec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for DVec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl AddAssign for DVec3 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl SubAssign for DVec3 {
    fn sub_assign(&mut self, o: Self) {
        *self = *self - o;
    }
}

impl std::ops::Index<usize> for DVec3 {
    type Output = f64;
    fn index(&self, axis: usize) -> &f64 {
        [&self.x, &self.y, &self.z][axis]
    }
}

impl Neg for DVec3 {
    type Output = Self;
    fn neg(self) -> Self {
        self * -1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IVec3 {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl IVec3 {
    pub const ZERO: Self = Self::new(0, 0, 0);
    pub const X: Self = Self::new(1, 0, 0);
    pub const Y: Self = Self::new(0, 1, 0);
    pub const Z: Self = Self::new(0, 0, 1);
    pub const NEG_Y: Self = Self::new(0, -1, 0);

    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub fn from_array([x, y, z]: [i32; 3]) -> Self {
        Self { x, y, z }
    }

    pub fn to_array(self) -> [i32; 3] {
        [self.x, self.y, self.z]
    }

    pub fn as_dvec3(self) -> DVec3 {
        DVec3::new(self.x.into(), self.y.into(), self.z.into())
    }
}

impl Add for IVec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for IVec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Add<f64> for DVec3 {
    type Output = Self;
    fn add(self, o: f64) -> Self {
        Self::new(self.x + o, self.y + o, self.z + o)
    }
}

impl Sub<f64> for DVec3 {
    type Output = Self;
    fn sub(self, o: f64) -> Self {
        self + -o
    }
}

impl Mul<f64> for DVec3 {
    type Output = Self;
    fn mul(self, o: f64) -> Self {
        Self::new(self.x * o, self.y * o, self.z * o)
    }
}

impl std::ops::Div<f64> for DVec3 {
    type Output = Self;
    fn div(self, o: f64) -> Self {
        self * (1.0 / o)
    }
}

static SEED: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

/// From 0 up to 1.
pub fn rand() -> f64 {
    let mut x = SEED.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

struct Raw<'a>(&'a str);

impl Component for Raw<'_> {
    type Value = Tag;
    fn id(&self) -> &str {
        self.0
    }
    fn decode(&self, value: &Tag) -> Option<Tag> {
        Some(value.clone())
    }
    fn encode(&self, value: Tag) -> Tag {
        value
    }
}

/// A component the stack itself has.
pub fn own(stack: &ItemStack, id: &str) -> Option<Tag> {
    stack.components().and_then(|c| c.as_nbt().iter().find(|(k, _)| k.to_string_lossy() == id).map(|(_, v)| v.clone()))
}

pub fn set_component(stack: &mut ItemStack, id: &str, value: Option<Tag>) {
    let Some(value) = value else {
        stack.remove(&Raw(id));
        return;
    };
    let mut patch = Compound::new();
    patch.insert(id.into(), value);
    let _ = stack.apply_components(&patch);
}

pub fn rotate(v: DVec3, deg: f64, axis: usize) -> DVec3 {
    if deg == 0.0 {
        return v;
    }
    let (s, c) = deg.to_radians().sin_cos();
    match axis {
        0 => DVec3::new(v.x, v.y * c - v.z * s, v.z * c + v.y * s),
        1 => DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s),
        _ => DVec3::new(v.x * c - v.y * s, v.y * c + v.x * s, v.z),
    }
}

pub fn look_angle(yaw: f32, pitch: f32) -> DVec3 {
    let (p, y) = ((pitch as f64).to_radians(), (-yaw as f64).to_radians());
    let (yc, ys, pc, ps) = (y.cos(), y.sin(), p.cos(), p.sin());
    DVec3::new(ys * pc, -ps, yc * pc)
}

pub fn color(c: &str) -> mod_api::text::TextStyle {
    let mut s = mod_api::text::TextStyle::default();
    s.color = Some(c.into());
    s
}

pub fn stack_of(host: &dyn Host, id: &str, n: u32) -> Option<ItemStack> {
    ItemStack::new(host.item_key(&Identifier::parse(id).ok()?)?, n)
}

pub fn hurt_typed(
    host: &mut dyn ServerHost,
    ent: EntityRef,
    ty: &str,
    fallback: &str,
    amount: f32,
    direct: Option<EntityRef>,
    causing: Option<EntityRef>,
) -> Option<bool> {
    let known = host.registry_entry("minecraft:damage_type", ty).is_some();
    ent.hurt(host, if known { ty } else { fallback }, amount, direct, causing)
}

pub fn uuid_text(u: u128) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        (u >> 96) as u32,
        ((u >> 80) & 0xffff) as u16,
        ((u >> 64) & 0xffff) as u16,
        ((u >> 48) & 0xffff) as u16,
        u & 0xffff_ffff_ffff
    )
}

static MODELS: Mutex<Option<HashMap<&'static str, ModelRef>>> = Mutex::new(None);

pub fn model_ref(id: &str) -> Option<ModelRef> {
    MODELS.lock().ok()?.as_ref()?.get(id).copied()
}

pub fn resolve(mut get: impl FnMut(&str) -> Option<ModelRef>) {
    let ids = crate::extendo::MODELS.iter().chain(&crate::potato::MODELS).chain(&crate::backtank::MODELS);
    let found = ids.filter_map(|id| Some((*id, get(id)?))).collect();
    if let Ok(mut models) = MODELS.lock() {
        *models = Some(found);
    }
}
