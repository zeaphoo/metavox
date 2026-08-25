// Reference generator for bit-exact noise parity tests.
// Reproduces Minecraft 1.21.11's ImprovedNoise / PerlinNoise / NormalNoise /
// BlendedNoise exactly (see net/minecraft/world/level/levelgen/synth/*).
// Compile & run with a JDK:  javac McRef.java && java McRef
// The printed values are asserted verbatim in src/noise.rs tests.
import java.security.MessageDigest;

public class McRef {
    // ── RandomSupport / Xoroshiro ────────────────────────────────────
    static final long GOLDEN = -7046029254386353131L;
    static final long SILVER = 7640891576956012809L;

    static long mixStafford13(long i) {
        i = (i ^ i >>> 30) * -4658895280553007687L;
        i = (i ^ i >>> 27) * -7723592293110705685L;
        return i ^ i >>> 31;
    }
    static long[] upgrade(long i) {
        long j = i ^ SILVER;
        long k = j + GOLDEN;
        return new long[]{mixStafford13(j), mixStafford13(k)};
    }
    static long[] md5(String s) throws Exception {
        byte[] b = MessageDigest.getInstance("MD5").digest(s.getBytes("UTF-8"));
        long a = 0, c = 0;
        for (int x = 0; x < 8; x++) a = (a << 8) | (b[x] & 0xff);
        for (int x = 8; x < 16; x++) c = (c << 8) | (b[x] & 0xff);
        return new long[]{a, c};
    }

    interface RandomSource {
        long nextLong();
        int nextInt();
        int nextInt(int bound);
        double nextDouble();
        void consumeCount(int n);
        RandomSource fork();
        PositionalRandomFactory forkPositional();
    }
    interface PositionalRandomFactory {
        RandomSource fromHashOf(String s);
    }

    static class Xoroshiro implements RandomSource {
        long lo, hi;
        Xoroshiro(long l, long h) {
            lo = l; hi = h;
            if ((lo | hi) == 0L) { lo = GOLDEN; hi = SILVER; }
        }
        static Xoroshiro fromSeed(long seed) {
            long[] u = upgrade(seed);
            return new Xoroshiro(u[0], u[1]);
        }
        public long nextLong() {
            long i = lo, j = hi;
            long k = Long.rotateLeft(i + j, 17) + i;
            j ^= i;
            lo = Long.rotateLeft(i, 49) ^ j ^ j << 21;
            hi = Long.rotateLeft(j, 28);
            return k;
        }
        public int nextInt() { return (int) nextLong(); }
        long nextBits(int b) { return nextLong() >>> (64 - b); }
        public double nextDouble() { return (double) nextBits(53) * 1.1102230246251565E-16D; }
        public int nextInt(int i) {
            long j = Integer.toUnsignedLong(nextInt());
            long k = j * (long) i;
            long l = k & 4294967295L;
            if (l < (long) i) {
                for (int i1 = Integer.remainderUnsigned(~i + 1, i); l < (long) i1; l = k & 4294967295L) {
                    j = Integer.toUnsignedLong(nextInt());
                    k = j * (long) i;
                }
            }
            return (int) (k >> 32);
        }
        public void consumeCount(int n) { for (int x = 0; x < n; x++) nextLong(); }
        public RandomSource fork() { return new Xoroshiro(nextLong(), nextLong()); }
        public PositionalRandomFactory forkPositional() {
            final long sl = nextLong(), sh = nextLong();
            return new PositionalRandomFactory() {
                public RandomSource fromHashOf(String s) {
                    try {
                        long[] h = md5(s);
                        return new Xoroshiro(h[0] ^ sl, h[1] ^ sh);
                    } catch (Exception e) { throw new RuntimeException(e); }
                }
            };
        }
    }

    // ── Mth ──────────────────────────────────────────────────────────
    static int floor(double d) { int i = (int) d; return d < (double) i ? i - 1 : i; }
    static long lfloor(double d) { long i = (long) d; return d < (double) i ? i - 1 : i; }
    static double smoothstep(double d) { return d * d * d * (d * (d * 6.0D - 15.0D) + 10.0D); }
    static double lerp(double t, double a, double b) { return a + t * (b - a); }
    static double lerp2(double a, double b, double c, double d, double e, double f) {
        return lerp(b, lerp(a, c, d), lerp(a, e, f));
    }
    static double lerp3(double a, double b, double c, double d, double e, double f, double g,
                        double h, double i, double j, double k) {
        return lerp(c, lerp2(a, b, d, e, f, g), lerp2(a, b, h, i, j, k));
    }
    static double clampedLerp(double t, double a, double b) {
        return t < 0.0D ? a : (t > 1.0D ? b : lerp(t, a, b));
    }

    // ── ImprovedNoise ────────────────────────────────────────────────
    static final int[][] GRADIENT = {
        {1,1,0},{-1,1,0},{1,-1,0},{-1,-1,0},{1,0,1},{-1,0,1},{1,0,-1},{-1,0,-1},
        {0,1,1},{0,-1,1},{0,1,-1},{0,-1,-1},{1,1,0},{0,-1,1},{-1,1,0},{0,-1,-1}
    };
    static double gradDot(int i, double x, double y, double z) {
        int[] g = GRADIENT[i & 15];
        return (double) g[0] * x + (double) g[1] * y + (double) g[2] * z;
    }

    static class ImprovedNoise {
        byte[] p = new byte[256];
        double xo, yo, zo;
        ImprovedNoise(RandomSource r) {
            xo = r.nextDouble() * 256.0D;
            yo = r.nextDouble() * 256.0D;
            zo = r.nextDouble() * 256.0D;
            for (int i = 0; i < 256; i++) p[i] = (byte) i;
            for (int i = 0; i < 256; i++) {
                int j = r.nextInt(256 - i);
                byte b0 = p[i]; p[i] = p[i + j]; p[i + j] = b0;
            }
        }
        int p(int i) { return p[i & 255] & 255; }
        double noise(double x, double y, double z) { return noise(x, y, z, 0.0D, 0.0D); }
        double noise(double d0, double d1, double d2, double d3, double d4) {
            double d5 = d0 + xo, d6 = d1 + yo, d7 = d2 + zo;
            int i = floor(d5), j = floor(d6), k = floor(d7);
            double d8 = d5 - i, d9 = d6 - j, d10 = d7 - k;
            double d11;
            if (d3 != 0.0D) {
                double d12 = (d4 >= 0.0D && d4 < d9) ? d4 : d9;
                d11 = (double) floor(d12 / d3 + 1.0000000116860974E-7D) * d3;
            } else { d11 = 0.0D; }
            return sampleAndLerp(i, j, k, d8, d9 - d11, d10, d9);
        }
        double sampleAndLerp(int i, int j, int k, double d0, double d1, double d2, double d3) {
            int l = p(i), i1 = p(i + 1);
            int j1 = p(l + j), k1 = p(l + j + 1), l1 = p(i1 + j), i2 = p(i1 + j + 1);
            double d4 = gradDot(p(j1 + k), d0, d1, d2);
            double d5 = gradDot(p(l1 + k), d0 - 1.0D, d1, d2);
            double d6 = gradDot(p(k1 + k), d0, d1 - 1.0D, d2);
            double d7 = gradDot(p(i2 + k), d0 - 1.0D, d1 - 1.0D, d2);
            double d8 = gradDot(p(j1 + k + 1), d0, d1, d2 - 1.0D);
            double d9 = gradDot(p(l1 + k + 1), d0 - 1.0D, d1, d2 - 1.0D);
            double d10 = gradDot(p(k1 + k + 1), d0, d1 - 1.0D, d2 - 1.0D);
            double d11 = gradDot(p(i2 + k + 1), d0 - 1.0D, d1 - 1.0D, d2 - 1.0D);
            double d12 = smoothstep(d0), d13 = smoothstep(d3), d14 = smoothstep(d2);
            return lerp3(d12, d13, d14, d4, d5, d6, d7, d8, d9, d10, d11);
        }
    }

    // ── PerlinNoise ──────────────────────────────────────────────────
    static double perlinWrap(double d) { return d - (double) lfloor(d / 3.3554432E7D + 0.5D) * 3.3554432E7D; }

    static class PerlinNoise {
        ImprovedNoise[] noiseLevels;
        int firstOctave;
        double[] amplitudes;
        double lowestFreqInputFactor, lowestFreqValueFactor, maxValue;

        // modern create(RandomSource, firstOctave, amplitudes)
        PerlinNoise(RandomSource r, int firstOctave, double[] amplitudes, boolean modern) {
            this.firstOctave = firstOctave;
            this.amplitudes = amplitudes;
            int i = amplitudes.length;
            int j = -firstOctave;
            noiseLevels = new ImprovedNoise[i];
            if (modern) {
                PositionalRandomFactory f = r.forkPositional();
                for (int k = 0; k < i; k++) {
                    if (amplitudes[k] != 0.0D) {
                        int l = firstOctave + k;
                        noiseLevels[k] = new ImprovedNoise(f.fromHashOf("octave_" + l));
                    }
                }
            } else {
                ImprovedNoise first = new ImprovedNoise(r);
                if (j >= 0 && j < i && amplitudes[j] != 0.0D) noiseLevels[j] = first;
                for (int k = j - 1; k >= 0; k--) {
                    if (k < i) {
                        if (amplitudes[k] != 0.0D) noiseLevels[k] = new ImprovedNoise(r);
                        else r.consumeCount(262);
                    } else r.consumeCount(262);
                }
            }
            lowestFreqInputFactor = Math.pow(2.0D, -j);
            lowestFreqValueFactor = Math.pow(2.0D, i - 1) / (Math.pow(2.0D, i) - 1.0D);
            maxValue = edgeValue(2.0D);
        }
        // legacy for blended noise from an octave range
        static PerlinNoise legacy(RandomSource r, int minOct, int maxOct) {
            int first = minOct;
            int len = maxOct - minOct + 1;
            double[] amps = new double[len];
            for (int o = minOct; o <= maxOct; o++) amps[o - minOct] = 1.0D;
            return new PerlinNoise(r, first, amps, false);
        }
        double edgeValue(double d0) {
            double d1 = 0, d2 = lowestFreqValueFactor;
            for (int i = 0; i < noiseLevels.length; i++) {
                if (noiseLevels[i] != null) d1 += amplitudes[i] * d0 * d2;
                d2 /= 2.0D;
            }
            return d1;
        }
        double maxBrokenValue(double d0) { return edgeValue(d0 + 2.0D); }
        ImprovedNoise getOctaveNoise(int i) { return noiseLevels[noiseLevels.length - 1 - i]; }
        double getValue(double x, double y, double z) { return getValue(x, y, z, 0, 0, false); }
        double getValue(double d0, double d1, double d2, double d3, double d4, boolean flag) {
            double d5 = 0, d6 = lowestFreqInputFactor, d7 = lowestFreqValueFactor;
            for (int i = 0; i < noiseLevels.length; i++) {
                ImprovedNoise in = noiseLevels[i];
                if (in != null) {
                    double d8 = in.noise(perlinWrap(d0 * d6), flag ? -in.yo : perlinWrap(d1 * d6),
                                         perlinWrap(d2 * d6), d3 * d6, d4 * d6);
                    d5 += amplitudes[i] * d8 * d7;
                }
                d6 *= 2.0D; d7 /= 2.0D;
            }
            return d5;
        }
    }

    // ── NormalNoise ──────────────────────────────────────────────────
    static double expectedDeviation(int i) { return 0.1D * (1.0D + 1.0D / (i + 1)); }

    static class NormalNoise {
        static final double INPUT_FACTOR = 1.0181268882175227D;
        PerlinNoise first, second;
        double valueFactor, maxValue;
        NormalNoise(RandomSource r, int firstOctave, double[] amplitudes) {
            first = new PerlinNoise(r, firstOctave, amplitudes, true);
            second = new PerlinNoise(r, firstOctave, amplitudes, true);
            int j = Integer.MAX_VALUE, k = Integer.MIN_VALUE;
            for (int l = 0; l < amplitudes.length; l++) {
                if (amplitudes[l] != 0.0D) { j = Math.min(j, l); k = Math.max(k, l); }
            }
            valueFactor = 0.16666666666666666D / expectedDeviation(k - j);
            maxValue = (first.maxValue + second.maxValue) * valueFactor;
        }
        double getValue(double x, double y, double z) {
            return (first.getValue(x, y, z)
                    + second.getValue(x * INPUT_FACTOR, y * INPUT_FACTOR, z * INPUT_FACTOR)) * valueFactor;
        }
    }

    // ── BlendedNoise ─────────────────────────────────────────────────
    static class BlendedNoise {
        PerlinNoise minLimit, maxLimit, main;
        double xzMultiplier, yMultiplier, xzFactor, yFactor, smearScaleMultiplier, maxValue;
        BlendedNoise(RandomSource r, double xzScale, double yScale, double xzFactor, double yFactor, double smear) {
            minLimit = PerlinNoise.legacy(r, -15, 0);
            maxLimit = PerlinNoise.legacy(r, -15, 0);
            main = PerlinNoise.legacy(r, -7, 0);
            this.xzFactor = xzFactor; this.yFactor = yFactor; this.smearScaleMultiplier = smear;
            xzMultiplier = 684.412D * xzScale;
            yMultiplier = 684.412D * yScale;
            maxValue = minLimit.maxBrokenValue(yMultiplier);
        }
        double compute(int bx, int by, int bz) {
            double d0 = bx * xzMultiplier, d1 = by * yMultiplier, d2 = bz * xzMultiplier;
            double d3 = d0 / xzFactor, d4 = d1 / yFactor, d5 = d2 / xzFactor;
            double d6 = yMultiplier * smearScaleMultiplier, d7 = d6 / yFactor;
            double d8 = 0, d9 = 0, d10 = 0, d11 = 1.0D;
            for (int i = 0; i < 8; i++) {
                ImprovedNoise in = main.getOctaveNoise(i);
                if (in != null) d10 += in.noise(perlinWrap(d3*d11), perlinWrap(d4*d11), perlinWrap(d5*d11), d7*d11, d4*d11) / d11;
                d11 /= 2.0D;
            }
            double d12 = (d10 / 10.0D + 1.0D) / 2.0D;
            boolean f1 = d12 >= 1.0D, f2 = d12 <= 0.0D;
            d11 = 1.0D;
            for (int j = 0; j < 16; j++) {
                double d13 = perlinWrap(d0*d11), d14 = perlinWrap(d1*d11), d15 = perlinWrap(d2*d11), d16 = d6*d11;
                if (!f1) { ImprovedNoise in = minLimit.getOctaveNoise(j); if (in != null) d8 += in.noise(d13,d14,d15,d16,d1*d11)/d11; }
                if (!f2) { ImprovedNoise in = maxLimit.getOctaveNoise(j); if (in != null) d9 += in.noise(d13,d14,d15,d16,d1*d11)/d11; }
                d11 /= 2.0D;
            }
            return clampedLerp(d12, d8 / 512.0D, d9 / 512.0D) / 128.0D;
        }
    }

    // ── CubicSpline (net.minecraft.util.CubicSpline) ─────────────────
    interface CoordFn { double apply(int x, int y, int z); }

    static abstract class Spline {
        abstract float apply(int x, int y, int z);
    }
    static class SConst extends Spline {
        final float v;
        SConst(float v) { this.v = v; }
        float apply(int x, int y, int z) { return v; }
    }
    static class SMulti extends Spline {
        final CoordFn coord;
        final float[] locations;
        final Spline[] values;
        final float[] derivatives;
        SMulti(CoordFn coord, float[] locations, Spline[] values, float[] derivatives) {
            this.coord = coord; this.locations = locations; this.values = values; this.derivatives = derivatives;
        }
        static int binarySearch(int from, int to, java.util.function.IntPredicate p) {
            int i = from, k = to - i;
            while (k > 0) { int l = k / 2; int i1 = i + l; if (p.test(i1)) { k = l; } else { i = i1 + 1; k -= l + 1; } }
            return i;
        }
        static int findIntervalStart(float[] locs, float f) {
            return binarySearch(0, locs.length, (i) -> f < locs[i]) - 1;
        }
        static float linearExtend(float f, float[] locs, float value, float[] derivs, int idx) {
            float d = derivs[idx];
            return d == 0.0F ? value : value + d * (f - locs[idx]);
        }
        static float lerpF(float d, float a, float b) { return a + d * (b - a); }
        float apply(int x, int y, int z) {
            float f = (float) coord.apply(x, y, z);
            int i = findIntervalStart(locations, f);
            int j = locations.length - 1;
            if (i < 0) {
                return linearExtend(f, locations, values[0].apply(x, y, z), derivatives, 0);
            } else if (i == j) {
                return linearExtend(f, locations, values[j].apply(x, y, z), derivatives, j);
            } else {
                float f1 = locations[i];
                float f2 = locations[i + 1];
                float f3 = (f - f1) / (f2 - f1);
                float f6 = values[i].apply(x, y, z);
                float f7 = values[i + 1].apply(x, y, z);
                float f4 = derivatives[i];
                float f5 = derivatives[i + 1];
                float f8 = f4 * (f2 - f1) - (f7 - f6);
                float f9 = -f5 * (f2 - f1) + (f7 - f6);
                return lerpF(f3, f6, f7) + f3 * (1.0F - f3) * lerpF(f3, f8, f9);
            }
        }
    }

    // ── Noise params (reads the vanilla noise/*.json files) ──────────
    record NoiseParams(int firstOctave, double[] amplitudes) {}

    static NoiseParams readNoise(String dir, String id) throws Exception {
        String s = java.nio.file.Files.readString(java.nio.file.Path.of(dir, id + ".json"));
        int foIdx = s.indexOf("\"firstOctave\"");
        int colon = s.indexOf(':', foIdx);
        String num = s.substring(colon + 1).trim();
        StringBuilder nb = new StringBuilder();
        for (char c : num.toCharArray()) {
            if (Character.isDigit(c) || c == '-') nb.append(c); else break;
        }
        int firstOctave = Integer.parseInt(nb.toString());
        int aIdx = s.indexOf("\"amplitudes\"");
        int open = s.indexOf('[', aIdx);
        int close = s.indexOf(']', open);
        String[] parts = s.substring(open + 1, close).split(",");
        double[] amps = new double[parts.length];
        for (int i = 0; i < parts.length; i++) amps[i] = Double.parseDouble(parts[i].trim());
        return new NoiseParams(firstOctave, amps);
    }

    // ── main ─────────────────────────────────────────────────────────
    public static void main(String[] args) throws Exception {
        // PRNG goldens (kept in sync with random.rs)
        System.out.println("mixStafford13_1=" + mixStafford13(1L));
        System.out.println("mixStafford13_42=" + mixStafford13(42L));
        long[] u = upgrade(42L);
        System.out.println("upgrade42_lo=" + u[0]);
        System.out.println("upgrade42_hi=" + u[1]);
        Xoroshiro xs = Xoroshiro.fromSeed(12345L);
        StringBuilder sb = new StringBuilder();
        for (int x = 0; x < 8; x++) { if (x > 0) sb.append(","); sb.append(xs.nextLong()); }
        System.out.println("xoroshiro_12345=" + sb);

        // ImprovedNoise golden
        ImprovedNoise in = new ImprovedNoise(Xoroshiro.fromSeed(12345L));
        System.out.println("improved_xo=" + in.xo);
        System.out.println("improved_noise=" + in.noise(1.5D, 2.5D, 3.5D));
        System.out.println("improved_noise_clamped=" + in.noise(10.25D, 20.5D, 30.75D, 4.0D, 2.0D));

        // NormalNoise golden (first_octave=-3, amps=[1,1,1,0])
        NormalNoise nn = new NormalNoise(Xoroshiro.fromSeed(42L), -3, new double[]{1.0D, 1.0D, 1.0D, 0.0D});
        System.out.println("normal_value=" + nn.getValue(100.0D, 64.0D, 100.0D));
        System.out.println("normal_max=" + nn.maxValue);

        // BlendedNoise golden (overworld base: xz=0.25, y=0.125, xzF=80, yF=160, smear=8)
        BlendedNoise bn = new BlendedNoise(Xoroshiro.fromSeed(7L), 0.25D, 0.125D, 80.0D, 160.0D, 8.0D);
        System.out.println("blended_10_70_10=" + bn.compute(10, 70, 10));
        System.out.println("blended_0_0_0=" + bn.compute(0, 0, 0));
        System.out.println("blended_max=" + bn.maxValue);

        // CubicSpline golden — nested multipoint, f64 outer coordinate (exercises narrowing).
        // inner1: coord = z*0.03 + 0.1
        Spline inner1 = new SMulti(
            (x, y, z) -> (double) z * 0.03D + 0.1D,
            new float[]{-0.2F, 0.3F},
            new Spline[]{new SConst(-1.0F), new SConst(1.0F)},
            new float[]{0.5F, -0.5F});
        // inner2: coord = y*0.07 - 0.2
        Spline inner2 = new SMulti(
            (x, y, z) -> (double) y * 0.07D - 0.2D,
            new float[]{-0.4F, 0.0F, 0.4F},
            new Spline[]{new SConst(2.0F), new SConst(-2.0F), new SConst(2.0F)},
            new float[]{0.0F, 0.25F, 0.0F});
        // outer: coord = x*0.05 - 0.6
        Spline outer = new SMulti(
            (x, y, z) -> (double) x * 0.05D - 0.6D,
            new float[]{-0.5F, 0.0F, 0.5F},
            new Spline[]{inner1, new SConst(0.5F), inner2},
            new float[]{0.0F, 0.1F, 0.0F});
        int[] sxs = {0, 5, 10, 15, 20, 25, 30};
        int[] sys = {0, 7, 14};
        int[] szs = {0, 9, 18};
        for (int gx : sxs) for (int gy : sys) for (int gz : szs) {
            System.out.println("spline_" + gx + "_" + gy + "_" + gz + "=" + outer.apply(gx, gy, gz));
        }

        // ── RandomState noise-wiring goldens ─────────────────────────
        // random = XoroshiroRandomSource(seed).forkPositional(); each noise is
        // NormalNoise.create(random.fromHashOf("minecraft:<id>"), params).
        String noiseDir = args.length > 0 ? args[0]
            : "../../../../../.links/minecraft_client_1.21.11/data/minecraft/worldgen/noise";
        long wseed = 12345L;
        PositionalRandomFactory random = Xoroshiro.fromSeed(wseed).forkPositional();

        String[] ids = {"ridge", "continentalness", "offset", "jagged", "erosion", "temperature", "vegetation"};
        double[][] npts = {{100.0, 64.0, 100.0}, {0.0, 0.0, 0.0}, {-50.0, 30.0, 200.0}};
        for (String id : ids) {
            NoiseParams np = readNoise(noiseDir, id);
            NormalNoise nni = new NormalNoise(random.fromHashOf("minecraft:" + id), np.firstOctave(), np.amplitudes());
            for (double[] p : npts) {
                System.out.println("nn_" + id + "_" + (int) p[0] + "_" + (int) p[1] + "_" + (int) p[2]
                    + "=" + nni.getValue(p[0], p[1], p[2]));
            }
        }

        // BlendedNoise re-seeded from "minecraft:terrain" (overworld base_3d_noise).
        BlendedNoise bn2 = new BlendedNoise(random.fromHashOf("minecraft:terrain"), 0.25D, 0.125D, 80.0D, 160.0D, 8.0D);
        int[][] bpts = {{10, 70, 10}, {0, 0, 0}, {33, -20, 17}};
        for (int[] p : bpts) {
            System.out.println("bn_terrain_" + p[0] + "_" + p[1] + "_" + p[2] + "=" + bn2.compute(p[0], p[1], p[2]));
        }

        // ShiftA / ShiftB from the offset noise.
        NoiseParams off = readNoise(noiseDir, "offset");
        NormalNoise offsetNoise = new NormalNoise(random.fromHashOf("minecraft:offset"), off.firstOctave(), off.amplitudes());
        int[][] shpts = {{100, 100}, {0, 0}, {-50, 200}};
        for (int[] p : shpts) {
            System.out.println("shiftA_" + p[0] + "_" + p[1] + "=" + offsetNoise.getValue(p[0] * 0.25D, 0.0D, p[1] * 0.25D) * 4.0D);
            System.out.println("shiftB_" + p[0] + "_" + p[1] + "=" + offsetNoise.getValue(p[1] * 0.25D, p[0] * 0.25D, 0.0D) * 4.0D);
        }
    }
}
