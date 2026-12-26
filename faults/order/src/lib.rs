use std::hash::{BuildHasherDefault, Hasher};
#[derive(Default)]
pub struct Own(u64);
impl Hasher for Own {
    fn write(&mut self, _: &[u8]) { unreachable!() }
    fn write_u64(&mut self, id: u64) { self.0 = self.0.wrapping_add(id).wrapping_mul(0xf135_7aea_2e62_a9c5); }
    fn finish(&self) -> u64 { self.0.rotate_left(26) }
}
static mut OUT: [u32; 64] = [0; 64];
fn put<S: std::hash::BuildHasher + Default>() -> *const u32 {
    let mut m: im::HashMap<u64, (), S> = im::HashMap::default();
    for i in 1..=40u64 { m.insert(i, ()); }
    let v: Vec<u32> = m.keys().map(|k| *k as u32).collect();
    unsafe { let p = &raw mut OUT; for (i, x) in v.iter().enumerate() { (*p)[i] = *x; } p.cast() }
}
#[no_mangle] pub extern "C" fn own() -> *const u32 { put::<BuildHasherDefault<Own>>() }
#[no_mangle] pub extern "C" fn fx() -> *const u32 { put::<rustc_hash::FxBuildHasher>() }
#[no_mangle] pub extern "C" fn width() -> u32 { usize::BITS }
