use std::time::Instant;
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
pub struct Fh(u64);
impl Hasher for Fh {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 { 0xcbf29ce484222325u64 } else { self.0 };
        for &b in bytes { h ^= b as u64; h = h.wrapping_mul(0x100000001b3); }
        self.0 = h;
    }
    fn write_i32(&mut self, i: i32) { self.write(&i.to_le_bytes()); }
}
type FB = BuildHasherDefault<Fh>;
fn main() {
    let n = 15000u32;
    let mut m: std::collections::HashMap<[i32;3], u8, FB> = std::collections::HashMap::default();
    for i in 0..n { m.insert([i as i32, (i*7) as i32, (i*13) as i32], 1); }
    let mut acc = 0u8;
    let t = Instant::now();
    let mut hits = 0u32;
    for _ in 0..2000u32 {
        for i in 0..n {
            if m.get(&[i as i32, (i*7) as i32, (i*13) as i32]).is_some() { hits += 1; }
        }
    }
    let el = t.elapsed().as_secs_f64();
    println!("fast-hash 15k-map: {} gets in {:.1} ms ({:.1} ns/get), hits={}", 2000*n, el*1000.0, el*1e9/(2000.0*n as f64), hits);
    // std hash for comparison
    let mut m2: std::collections::HashMap<[i32;3], u8> = std::collections::HashMap::new();
    for i in 0..n { m2.insert([i as i32, (i*7) as i32, (i*13) as i32], 1); }
    let t = Instant::now();
    for _ in 0..2000u32 {
        for i in 0..n {
            if m2.get(&[i as i32, (i*7) as i32, (i*13) as i32]).is_some() { acc = acc.wrapping_add(1); }
        }
    }
    let el = t.elapsed().as_secs_f64();
    println!("std-hash 15k-map: {} gets in {:.1} ms ({:.1} ns/get)", 2000*n, el*1000.0, el*1e9/(2000.0*n as f64));
    let _ = acc;
}
