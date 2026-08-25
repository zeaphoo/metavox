import java.util.Random;

// Self-contained reimplementation of the decompiled SimplexNoise +
// PerlinSimplexNoise, driven by java.util.Random (the exact LCG used by
// LegacyRandomSource). Used ONLY to generate authoritative golden values.
class RS {
    final Random r;
    RS(long seed) { r = new Random(seed); }
    double nextDouble() { return r.nextDouble(); }
    int nextInt(int b) { return r.nextInt(b); }
    void consumeCount(int n) { for (int i = 0; i < n; i++) r.nextInt(); }
}

class SimplexNoise {
    static final int[][] GRADIENT = {{1,1,0},{-1,1,0},{1,-1,0},{-1,-1,0},{1,0,1},{-1,0,1},{1,0,-1},{-1,0,-1},{0,1,1},{0,-1,1},{0,1,-1},{0,-1,-1},{1,1,0},{0,-1,1},{-1,1,0},{0,-1,-1}};
    static final double SQRT_3 = Math.sqrt(3.0);
    static final double F2 = 0.5 * (SQRT_3 - 1.0);
    static final double G2 = (3.0 - SQRT_3) / 6.0;
    final int[] p = new int[512];
    final double xo, yo, zo;

    SimplexNoise(RS random) {
        xo = random.nextDouble() * 256.0;
        yo = random.nextDouble() * 256.0;
        zo = random.nextDouble() * 256.0;
        int i;
        for (i = 0; i < 256; p[i] = i++);
        for (i = 0; i < 256; ++i) {
            int j = random.nextInt(256 - i);
            int k = p[i];
            p[i] = p[j + i];
            p[j + i] = k;
        }
    }

    int p(int i) { return p[i & 255]; }
    static double dot(int[] g, double x, double y, double z) { return g[0]*x + g[1]*y + g[2]*z; }
    double corner(int gi, double x, double y, double z, double t0) {
        double t = t0 - x*x - y*y - z*z;
        if (t < 0) return 0;
        t *= t;
        return t * t * dot(GRADIENT[gi], x, y, z);
    }

    double getValue2d(double x, double y) {
        double s = (x + y) * F2;
        int i = (int) Math.floor(x + s);
        int j = (int) Math.floor(y + s);
        double t = (i + j) * G2;
        double x0 = i - t, y0 = j - t;
        double dx = x - x0, dy = y - y0;
        int i1, j1;
        if (dx > dy) { i1 = 1; j1 = 0; } else { i1 = 0; j1 = 1; }
        double x1 = dx - i1 + G2, y1 = dy - j1 + G2;
        double x2 = dx - 1.0 + 2.0 * G2, y2 = dy - 1.0 + 2.0 * G2;
        int ii = i & 255, jj = j & 255;
        int g0 = p(ii + p(jj)) % 12;
        int g1 = p(ii + i1 + p(jj + j1)) % 12;
        int g2 = p(ii + 1 + p(jj + 1)) % 12;
        return 70.0 * (corner(g0,dx,dy,0,0.5) + corner(g1,x1,y1,0,0.5) + corner(g2,x2,y2,0,0.5));
    }
}

class PerlinSimplexNoise {
    SimplexNoise[] levels;
    double hfi, hfv;

    PerlinSimplexNoise(RS random, int[] octaves) {
        java.util.Arrays.sort(octaves);
        int first = octaves[0], last = octaves[octaves.length - 1];
        int i = -first, j = last, k = i + j + 1;
        SimplexNoise base = new SimplexNoise(random);
        levels = new SimplexNoise[k];
        if (j >= 0 && j < k && contains(octaves, 0)) levels[j] = base;
        for (int i1 = j + 1; i1 < k; ++i1) {
            if (i1 >= 0 && contains(octaves, last - i1)) levels[i1] = new SimplexNoise(random);
            else random.consumeCount(262);
        }
        if (j > 0) {
            throw new IllegalStateException("positive octaves not needed for golden gen");
        }
        hfi = Math.pow(2.0, j);
        hfv = 1.0 / (Math.pow(2.0, k) - 1.0);
    }

    static boolean contains(int[] a, int v) { for (int x : a) if (x == v) return true; return false; }

    double getValue(double x, double y, boolean useOffset) {
        double acc = 0, inf = hfi, vf = hfv;
        for (SimplexNoise n : levels) {
            if (n != null) {
                acc += n.getValue2d(x*inf + (useOffset ? n.xo : 0), y*inf + (useOffset ? n.yo : 0)) * vf;
            }
            inf /= 2.0; vf *= 2.0;
        }
        return acc;
    }
}

public class SimplexGolden {
    public static void main(String[] a) {
        double[][] pts = {{0,0},{1,1},{10,20},{-5,7},{100.5,200.25},{8.0,8.0},{0.05,0.2}};

        PerlinSimplexNoise temp = new PerlinSimplexNoise(new RS(1234), new int[]{0});
        System.out.println("TEMPERATURE_NOISE seed=1234 [0]:");
        for (double[] p : pts) System.out.println("  " + p[0] + "," + p[1] + " -> " + temp.getValue(p[0], p[1], false));

        PerlinSimplexNoise frozen = new PerlinSimplexNoise(new RS(3456), new int[]{-2,-1,0});
        System.out.println("FROZEN_TEMPERATURE_NOISE seed=3456 [-2,-1,0]:");
        for (double[] p : pts) System.out.println("  " + p[0] + "," + p[1] + " -> " + frozen.getValue(p[0], p[1], false));

        PerlinSimplexNoise info = new PerlinSimplexNoise(new RS(2345), new int[]{0});
        System.out.println("BIOME_INFO_NOISE seed=2345 [0]:");
        for (double[] p : pts) System.out.println("  " + p[0] + "," + p[1] + " -> " + info.getValue(p[0], p[1], false));
    }
}
