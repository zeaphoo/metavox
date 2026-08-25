import java.security.MessageDigest;

// Replicates Guava Hashing.sha256().hashLong(seed).asLong() and the
// BiomeManager.getBiome corner-selection (zoom/fiddle) to generate golden
// values for the Rust port. The corner selection depends only on the
// obfuscated seed and the block position, not on the biome source.
public class BiomeZoomGolden {
    static long lcNext(long i, long j) {
        i *= i * 6364136223846793005L + 1442695040888963407L;
        i += j;
        return i;
    }
    static double getFiddle(long i) {
        double d0 = (double) Math.floorMod(i >> 24, 1024) / 1024.0D;
        return (d0 - 0.5D) * 0.9D;
    }
    static double sq(double x) { return x * x; }
    static double fiddledDistance(long seed, int j, int k, int l, double d0, double d1, double d2) {
        long i1 = lcNext(seed, j);
        i1 = lcNext(i1, k);
        i1 = lcNext(i1, l);
        i1 = lcNext(i1, j);
        i1 = lcNext(i1, k);
        i1 = lcNext(i1, l);
        double d3 = getFiddle(i1);
        i1 = lcNext(i1, seed);
        double d4 = getFiddle(i1);
        i1 = lcNext(i1, seed);
        double d5 = getFiddle(i1);
        return sq(d2 + d5) + sq(d1 + d4) + sq(d0 + d3);
    }
    static long obfuscateSeed(long seed) throws Exception {
        MessageDigest md = MessageDigest.getInstance("SHA-256");
        byte[] in = new byte[8];
        for (int i = 0; i < 8; i++) in[i] = (byte)(seed >>> (8*i)); // little-endian
        byte[] h = md.digest(in);
        long out = 0;
        for (int i = 0; i < 8; i++) out |= (h[i] & 0xffL) << (8*i); // little-endian
        return out;
    }
    // Returns the winning noise-biome cell (l1,l2,i3) for a block position.
    static long getBiomeCell(long zoomSeed, int x, int y, int z) {
        int i = x - 2, j = y - 2, k = z - 2;
        int l = i >> 2, i1 = j >> 2, j1 = k >> 2;
        double d0 = (i & 3) / 4.0D, d1 = (j & 3) / 4.0D, d2 = (k & 3) / 4.0D;
        int k1 = 0; double d3 = Double.POSITIVE_INFINITY;
        for (int l1 = 0; l1 < 8; l1++) {
            boolean fx = (l1 & 4) == 0, fy = (l1 & 2) == 0, fz = (l1 & 1) == 0;
            int i2 = fx ? l : l + 1, j2 = fy ? i1 : i1 + 1, k2 = fz ? j1 : j1 + 1;
            double d4 = fx ? d0 : d0 - 1.0D, d5 = fy ? d1 : d1 - 1.0D, d6 = fz ? d2 : d2 - 1.0D;
            double d7 = fiddledDistance(zoomSeed, i2, j2, k2, d4, d5, d6);
            if (d3 > d7) { k1 = l1; d3 = d7; }
        }
        int rl = (k1 & 4) == 0 ? l : l + 1;
        int rl2 = (k1 & 2) == 0 ? i1 : i1 + 1;
        int ri3 = (k1 & 1) == 0 ? j1 : j1 + 1;
        return ((long)(rl & 0x1FFFFF) << 42) | ((long)(rl2 & 0x1FFFFF) << 21) | (long)(ri3 & 0x1FFFFF);
    }
    public static void main(String[] a) throws Exception {
        long seed = 12345L;
        long zs = obfuscateSeed(seed);
        System.out.println("obfuscateSeed(12345)=" + zs);
        int[][] pts = {{0,64,0},{10,70,10},{-5,40,7},{100,80,200},{33,-20,17},{8,63,8},{123,45,-67}};
        for (int[] p : pts) {
            long c = getBiomeCell(zs, p[0], p[1], p[2]);
            int rl = (int)((c >> 42) & 0x1FFFFF); if (rl >= 0x100000) rl -= 0x200000;
            int rl2 = (int)((c >> 21) & 0x1FFFFF); if (rl2 >= 0x100000) rl2 -= 0x200000;
            int ri3 = (int)(c & 0x1FFFFF); if (ri3 >= 0x100000) ri3 -= 0x200000;
            System.out.println("cell_" + p[0] + "_" + p[1] + "_" + p[2] + "=" + rl + "," + rl2 + "," + ri3);
        }
    }
}
