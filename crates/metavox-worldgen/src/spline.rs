//! CubicSpline — 1:1 port of `net.minecraft.util.CubicSpline`.
//!
//! Minecraft's terrain-shaping splines (offset / factor / jaggedness) are
//! recursive cubic-Hermite splines that operate entirely in **`float` (f32)**.
//! The coordinate density function is evaluated as f64 then narrowed to f32;
//! every location, derivative, value and intermediate is f32; the final result
//! is widened back to f64 for the density DAG. Reproducing this exactly is
//! required for bit-exact terrain.

use crate::density::{DensityContext, DensityFunction, DfRef};
use std::sync::Arc;

/// `Mth.lerp(float, float, float)` — single-precision.
#[inline]
fn lerp_f32(delta: f32, start: f32, end: f32) -> f32 {
    start + delta * (end - start)
}

/// `Mth.binarySearch(int from, int to, IntPredicate)` — first index in
/// `[from, to)` where the predicate holds (predicate is monotone).
fn binary_search(from: i32, to: i32, mut predicate: impl FnMut(i32) -> bool) -> i32 {
    let mut i = from;
    let mut k = to - i;
    while k > 0 {
        let l = k / 2;
        let i1 = i + l;
        if predicate(i1) {
            k = l;
        } else {
            i = i1 + 1;
            k -= l + 1;
        }
    }
    i
}

/// A recursive cubic spline. Matches `CubicSpline.Constant` / `CubicSpline.Multipoint`.
pub enum Spline {
    Constant(f32),
    Multipoint(Multipoint),
}

pub struct Multipoint {
    /// The coordinate density function (evaluated as f64, narrowed to f32).
    pub coordinate: DfRef,
    pub locations: Vec<f32>,
    pub values: Vec<Spline>,
    pub derivatives: Vec<f32>,
}

impl Spline {
    pub fn constant(v: f32) -> Self {
        Spline::Constant(v)
    }

    pub fn multipoint(coordinate: DfRef, locations: Vec<f32>, values: Vec<Spline>, derivatives: Vec<f32>) -> Self {
        Spline::Multipoint(Multipoint { coordinate, locations, values, derivatives })
    }

    /// `CubicSpline.apply(C)` — evaluate in single precision.
    pub fn apply(&self, ctx: &DensityContext) -> f32 {
        match self {
            Spline::Constant(v) => *v,
            Spline::Multipoint(m) => m.apply(ctx),
        }
    }
}

impl Multipoint {
    /// `Multipoint.apply` — exact port of the Java evaluation.
    fn apply(&self, ctx: &DensityContext) -> f32 {
        let f = self.coordinate.compute(ctx) as f32;
        let i = find_interval_start(&self.locations, f);
        let j = (self.locations.len() - 1) as i32;

        if i < 0 {
            linear_extend(f, &self.locations, self.values[0].apply(ctx), &self.derivatives, 0)
        } else if i == j {
            linear_extend(f, &self.locations, self.values[j as usize].apply(ctx), &self.derivatives, j as usize)
        } else {
            let i = i as usize;
            let f1 = self.locations[i];
            let f2 = self.locations[i + 1];
            let f3 = (f - f1) / (f2 - f1);
            let f6 = self.values[i].apply(ctx);
            let f7 = self.values[i + 1].apply(ctx);
            let f4 = self.derivatives[i];
            let f5 = self.derivatives[i + 1];
            let f8 = f4 * (f2 - f1) - (f7 - f6);
            let f9 = -f5 * (f2 - f1) + (f7 - f6);
            lerp_f32(f3, f6, f7) + f3 * (1.0f32 - f3) * lerp_f32(f3, f8, f9)
        }
    }
}

/// `findIntervalStart` = `binarySearch(0, len, f < locations[i]) - 1`.
fn find_interval_start(locations: &[f32], f: f32) -> i32 {
    binary_search(0, locations.len() as i32, |i| f < locations[i as usize]) - 1
}

/// `linearExtend(f, locations, value, derivatives, idx)`.
fn linear_extend(f: f32, locations: &[f32], value: f32, derivatives: &[f32], idx: usize) -> f32 {
    let d = derivatives[idx];
    if d == 0.0f32 {
        value
    } else {
        value + d * (f - locations[idx])
    }
}

/// DensityFunction wrapper — matches `DensityFunctions.Spline`.
/// `compute = (double) spline.apply(point)`; the coordinate is narrowed to f32.
pub struct SplineDf {
    pub spline: Spline,
}

impl SplineDf {
    pub fn new(spline: Spline) -> DfRef {
        Arc::new(Self { spline })
    }
}

impl DensityFunction for SplineDf {
    fn compute(&self, ctx: &DensityContext) -> f64 {
        self.spline.apply(ctx) as f64
    }
    // min/max are metadata only (never affect `compute`), so wide bounds are fine.
    fn min_value(&self) -> f64 { f64::NEG_INFINITY }
    fn max_value(&self) -> f64 { f64::INFINITY }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::density::Constant;

    /// A coordinate that returns a fixed value regardless of position.
    fn coord(v: f64) -> DfRef { Constant::new(v) }

    #[test]
    fn constant_spline() {
        let s = Spline::constant(0.5);
        assert_eq!(s.apply(&DensityContext::new(0, 0, 0)), 0.5f32);
    }

    #[test]
    fn linear_between_two_points() {
        // locations [-1, 1], values [0, 2], derivatives [0, 0] → f(x)=x+1
        let s = Spline::multipoint(
            coord(0.0),
            vec![-1.0, 1.0],
            vec![Spline::constant(0.0), Spline::constant(2.0)],
            vec![0.0, 0.0],
        );
        // coordinate fixed at 0.0 → midpoint → 1.0
        assert!((s.apply(&DensityContext::new(0, 0, 0)) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn extrapolates_with_derivative() {
        // single segment [0,1] values [0,1] deriv [1,1]; coordinate 2.0 → beyond end
        let s = Spline::multipoint(
            coord(2.0),
            vec![0.0, 1.0],
            vec![Spline::constant(0.0), Spline::constant(1.0)],
            vec![1.0, 1.0],
        );
        // i == j (beyond last) → linearExtend with deriv[1]=1: 1.0 + 1*(2-1) = 2.0
        assert!((s.apply(&DensityContext::new(0, 0, 0)) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn nested_spline() {
        // outer coordinate = 0.5, inner spline as value
        let inner = Spline::multipoint(
            coord(0.0),
            vec![-1.0, 1.0],
            vec![Spline::constant(10.0), Spline::constant(20.0)],
            vec![0.0, 0.0],
        );
        let outer = Spline::multipoint(
            coord(0.5),
            vec![0.0, 1.0],
            vec![inner, Spline::constant(100.0)],
            vec![0.0, 0.0],
        );
        // outer at 0.5 → lerp(inner@0=15, 100) at t=0.5 → but inner applies its own coord (0.0) → 15
        // lerp(0.5, 15, 100) = 57.5
        assert!((outer.apply(&DensityContext::new(0, 0, 0)) - 57.5).abs() < 1e-4);
    }

    #[test]
    fn golden_bit_exact_vs_java() {
        // Position-dependent coordinate (f64, narrowed to f32 in apply) matching McRef.java.
        struct Lin { sx: f64, sy: f64, sz: f64, c: f64 }
        impl DensityFunction for Lin {
            fn compute(&self, ctx: &DensityContext) -> f64 {
                ctx.x as f64 * self.sx + ctx.y as f64 * self.sy + ctx.z as f64 * self.sz + self.c
            }
            fn min_value(&self) -> f64 { f64::NEG_INFINITY }
            fn max_value(&self) -> f64 { f64::INFINITY }
        }
        let lin = |sx, sy, sz, c| -> DfRef { Arc::new(Lin { sx, sy, sz, c }) };

        let inner1 = Spline::multipoint(
            lin(0.0, 0.0, 0.03, 0.1),
            vec![-0.2, 0.3],
            vec![Spline::constant(-1.0), Spline::constant(1.0)],
            vec![0.5, -0.5],
        );
        let inner2 = Spline::multipoint(
            lin(0.0, 0.07, 0.0, -0.2),
            vec![-0.4, 0.0, 0.4],
            vec![Spline::constant(2.0), Spline::constant(-2.0), Spline::constant(2.0)],
            vec![0.0, 0.25, 0.0],
        );
        let outer = Spline::multipoint(
            lin(0.05, 0.0, 0.0, -0.6),
            vec![-0.5, 0.0, 0.5],
            vec![inner1, Spline::constant(0.5), inner2],
            vec![0.0, 0.1, 0.0],
        );

        // Expected values printed verbatim by McRef.java (javac McRef.java && java McRef).
        let expected = |x: i32, y: i32, z: i32| -> f32 {
            match x {
                0 => match z { 0 => 0.35600007, 9 => 0.96500003, _ => 0.83000004 },
                5 => match z { 0 => 0.38395405, 9 => 0.86141, _ => 0.75557 },
                10 => match z { 0 => 0.47862402, 9 => 0.54196, _ => 0.52792 },
                15 => match y { 0 => 0.39665002, 7 => 0.67245126, _ => 0.83135 },
                20 => match y { 0 => 0.042399943, 7 => 1.1864645, _ => 1.8456 },
                25 | 30 => match y { 0 => -0.012500048, 7 => 1.2643577, _ => 2.0 },
                _ => unreachable!(),
            }
        };

        for gx in [0, 5, 10, 15, 20, 25, 30] {
            for gy in [0, 7, 14] {
                for gz in [0, 9, 18] {
                    let got = outer.apply(&DensityContext::new(gx, gy, gz));
                    assert_eq!(got, expected(gx, gy, gz), "mismatch at ({gx},{gy},{gz})");
                }
            }
        }
    }
}
