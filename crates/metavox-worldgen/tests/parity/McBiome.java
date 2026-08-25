// Biome reference: builds the overworld climate DAG from the vanilla JSON and
// the OverworldBiomeBuilder parameter table exactly as Minecraft 1.21.11 does,
// then resolves biomes with the same quantized squared-distance nearest-neighbour
// search (brute-force tie-breaking). Prints biome ids for a grid of biome cells.
//
// Run:  javac McBiome.java && java McBiome <worldgenDir> <seed>
// Reuses McDag's JSON parser / DAG builder and McRef's bit-exact noises.

import java.util.*;
import java.nio.file.*;

public class McBiome {

    // ── Climate primitives (transcribed from Climate.java) ──────────
    static long q(float f){ return (long)(f*10000.0F); }
    static long sq(long x){ return x*x; }

    static final class Par {
        final long min, max;
        Par(long min, long max){ this.min=min; this.max=max; }
        static Par point(float f){ return span(f,f); }
        static Par span(float a, float b){ if(a>b) throw new IllegalArgumentException("min > max"); return new Par(q(a),q(b)); }
        static Par span(Par a, Par b){ if(a.min>b.max) throw new IllegalArgumentException("min > max"); return new Par(a.min,b.max); }
        long distance(long i){ long j=i-max; long k=min-i; return j>0?j:Math.max(k,0L); }
    }

    static final class PP {
        final Par t,h,c,e,d,w; final long off;
        PP(Par t,Par h,Par c,Par e,Par d,Par w,float off){ this.t=t;this.h=h;this.c=c;this.e=e;this.d=d;this.w=w;this.off=q(off); }
        long fitness(long[] p){
            return sq(t.distance(p[0]))+sq(h.distance(p[1]))+sq(c.distance(p[2]))
                 +sq(e.distance(p[3]))+sq(d.distance(p[4]))+sq(w.distance(p[5]))+sq(off);
        }
    }

    // ── OverworldBiomeBuilder (transcribed from OverworldBiomeBuilder.java) ──
    static final float VALLEY_SIZE=0.05F, LOW_START=0.26666668F, HIGH_START=0.4F,
                       HIGH_END=0.93333334F, PEAK_START=0.56666666F, PEAK_END=0.7666667F;

    static final Par FULL=Par.span(-1.0F,1.0F);
    static final Par[] T={Par.span(-1.0F,-0.45F),Par.span(-0.45F,-0.15F),Par.span(-0.15F,0.2F),Par.span(0.2F,0.55F),Par.span(0.55F,1.0F)};
    static final Par[] H={Par.span(-1.0F,-0.35F),Par.span(-0.35F,-0.1F),Par.span(-0.1F,0.1F),Par.span(0.1F,0.3F),Par.span(0.3F,1.0F)};
    static final Par[] E={Par.span(-1.0F,-0.78F),Par.span(-0.78F,-0.375F),Par.span(-0.375F,-0.2225F),Par.span(-0.2225F,0.05F),Par.span(0.05F,0.45F),Par.span(0.45F,0.55F),Par.span(0.55F,1.0F)};
    static final Par FROZEN=T[0];
    static final Par UNFROZEN=Par.span(T[1],T[4]);
    static final Par MUSH_C=Par.span(-1.2F,-1.05F), DEEP_C=Par.span(-1.05F,-0.455F), OCEAN_C=Par.span(-0.455F,-0.19F),
                     COAST_C=Par.span(-0.19F,-0.11F), INLAND_C=Par.span(-0.11F,0.55F), NEAR_C=Par.span(-0.11F,0.03F),
                     MID_C=Par.span(0.03F,0.3F), FAR_C=Par.span(0.3F,1.0F);

    static final String[][] OCEANS={
        {"deep_frozen_ocean","deep_cold_ocean","deep_ocean","deep_lukewarm_ocean","warm_ocean"},
        {"frozen_ocean","cold_ocean","ocean","lukewarm_ocean","warm_ocean"}};
    static final String[][] MID={
        {"snowy_plains","snowy_plains","snowy_plains","snowy_taiga","taiga"},
        {"plains","plains","forest","taiga","old_growth_spruce_taiga"},
        {"flower_forest","plains","forest","birch_forest","dark_forest"},
        {"savanna","savanna","forest","jungle","jungle"},
        {"desert","desert","desert","desert","desert"}};
    static final String[][] MIDV={
        {"ice_spikes",null,"snowy_taiga",null,null},
        {null,null,null,null,"old_growth_pine_taiga"},
        {"sunflower_plains",null,null,"old_growth_birch_forest",null},
        {null,null,"plains","sparse_jungle","bamboo_jungle"},
        {null,null,null,null,null}};
    static final String[][] PLAT={
        {"snowy_plains","snowy_plains","snowy_plains","snowy_taiga","snowy_taiga"},
        {"meadow","meadow","forest","taiga","old_growth_spruce_taiga"},
        {"meadow","meadow","meadow","meadow","pale_garden"},
        {"savanna_plateau","savanna_plateau","forest","forest","jungle"},
        {"badlands","badlands","badlands","wooded_badlands","wooded_badlands"}};
    static final String[][] PLATV={
        {"ice_spikes",null,null,null,null},
        {"cherry_grove",null,"meadow","meadow","old_growth_pine_taiga"},
        {"cherry_grove","cherry_grove","forest","birch_forest",null},
        {null,null,null,null,null},
        {"eroded_badlands","eroded_badlands",null,null,null}};
    static final String[][] SHAT={
        {"windswept_gravelly_hills","windswept_gravelly_hills","windswept_hills","windswept_forest","windswept_forest"},
        {"windswept_gravelly_hills","windswept_gravelly_hills","windswept_hills","windswept_forest","windswept_forest"},
        {"windswept_hills","windswept_hills","windswept_hills","windswept_forest","windswept_forest"},
        {null,null,null,null,null},
        {null,null,null,null,null}};

    static List<PP> pps=new ArrayList<>();
    static List<String> bs=new ArrayList<>();
    static void add(Par t,Par h,Par c,Par e,Par d,Par w,float off,String b){ pps.add(new PP(t,h,c,e,d,w,off)); bs.add(b); }
    static void surf(Par t,Par h,Par c,Par e,Par pv,float off,String b){
        add(t,h,c,e,Par.point(0.0F),pv,off,b);
        add(t,h,c,e,Par.point(1.0F),pv,off,b);
    }

    // pick helpers
    static String midB(int i,int j,Par pv){ return pv.max<0?MID[i][j]:(MIDV[i][j]!=null?MIDV[i][j]:MID[i][j]); }
    static String midOrBad(int i,int j,Par pv){ return i==4?bad(j,pv):midB(i,j,pv); }
    static String midOrBadOrSlope(int i,int j,Par pv){ return i==0?slope(i,j,pv):midOrBad(i,j,pv); }
    static String maybeWind(int i,int j,Par pv,String b){ return (i>1&&j<4&&pv.max>=0)?"windswept_savanna":b; }
    static String shatCoast(int i,int j,Par pv){ String b=pv.max>=0?midB(i,j,pv):beach(i,j); return maybeWind(i,j,pv,b); }
    static String beach(int i,int j){ return i==0?"snowy_beach":(i==4?"desert":"beach"); }
    static String bad(int i,Par pv){ return i<2?(pv.max<0?"badlands":"eroded_badlands"):(i<3?"badlands":"wooded_badlands"); }
    static String plat(int i,int j,Par pv){ if(pv.max>=0&&PLATV[i][j]!=null) return PLATV[i][j]; return PLAT[i][j]; }
    static String peak(int i,int j,Par pv){ return i<=2?(pv.max<0?"jagged_peaks":"frozen_peaks"):(i==3?"stony_peaks":bad(j,pv)); }
    static String slope(int i,int j,Par pv){ return i>=3?plat(i,j,pv):(j<=1?"snowy_slopes":"grove"); }
    static String shat(int i,int j,Par pv){ return SHAT[i][j]!=null?SHAT[i][j]:midB(i,j,pv); }

    static void peaks(Par pv){
        for(int i=0;i<5;i++){ Par t=T[i]; for(int j=0;j<5;j++){ Par h=H[j];
            String m=midB(i,j,pv), mb=midOrBad(i,j,pv), mbs=midOrBadOrSlope(i,j,pv), p=plat(i,j,pv),
                   s=shat(i,j,pv), w=maybeWind(i,j,pv,s), pk=peak(i,j,pv);
            surf(t,h,Par.span(COAST_C,FAR_C),E[0],pv,0,pk);
            surf(t,h,Par.span(COAST_C,NEAR_C),E[1],pv,0,mbs);
            surf(t,h,Par.span(MID_C,FAR_C),E[1],pv,0,pk);
            surf(t,h,Par.span(COAST_C,NEAR_C),Par.span(E[2],E[3]),pv,0,m);
            surf(t,h,Par.span(MID_C,FAR_C),E[2],pv,0,p);
            surf(t,h,MID_C,E[3],pv,0,mb);
            surf(t,h,FAR_C,E[3],pv,0,p);
            surf(t,h,Par.span(COAST_C,FAR_C),E[4],pv,0,m);
            surf(t,h,Par.span(COAST_C,NEAR_C),E[5],pv,0,w);
            surf(t,h,Par.span(MID_C,FAR_C),E[5],pv,0,s);
            surf(t,h,Par.span(COAST_C,FAR_C),E[6],pv,0,m);
        }}
    }
    static void high(Par pv){
        for(int i=0;i<5;i++){ Par t=T[i]; for(int j=0;j<5;j++){ Par h=H[j];
            String m=midB(i,j,pv), mb=midOrBad(i,j,pv), mbs=midOrBadOrSlope(i,j,pv), p=plat(i,j,pv),
                   s=shat(i,j,pv), w=maybeWind(i,j,pv,m), sl=slope(i,j,pv), pk=peak(i,j,pv);
            surf(t,h,COAST_C,Par.span(E[0],E[1]),pv,0,m);
            surf(t,h,NEAR_C,E[0],pv,0,sl);
            surf(t,h,Par.span(MID_C,FAR_C),E[0],pv,0,pk);
            surf(t,h,NEAR_C,E[1],pv,0,mbs);
            surf(t,h,Par.span(MID_C,FAR_C),E[1],pv,0,sl);
            surf(t,h,Par.span(COAST_C,NEAR_C),Par.span(E[2],E[3]),pv,0,m);
            surf(t,h,Par.span(MID_C,FAR_C),E[2],pv,0,p);
            surf(t,h,MID_C,E[3],pv,0,mb);
            surf(t,h,FAR_C,E[3],pv,0,p);
            surf(t,h,Par.span(COAST_C,FAR_C),E[4],pv,0,m);
            surf(t,h,Par.span(COAST_C,NEAR_C),E[5],pv,0,w);
            surf(t,h,Par.span(MID_C,FAR_C),E[5],pv,0,s);
            surf(t,h,Par.span(COAST_C,FAR_C),E[6],pv,0,m);
        }}
    }
    static void mid(Par pv){
        surf(FULL,FULL,COAST_C,Par.span(E[0],E[2]),pv,0,"stony_shore");
        surf(Par.span(T[1],T[2]),FULL,Par.span(NEAR_C,FAR_C),E[6],pv,0,"swamp");
        surf(Par.span(T[3],T[4]),FULL,Par.span(NEAR_C,FAR_C),E[6],pv,0,"mangrove_swamp");
        for(int i=0;i<5;i++){ Par t=T[i]; for(int j=0;j<5;j++){ Par h=H[j];
            String m=midB(i,j,pv), mb=midOrBad(i,j,pv), mbs=midOrBadOrSlope(i,j,pv), s=shat(i,j,pv),
                   p=plat(i,j,pv), be=beach(i,j), w=maybeWind(i,j,pv,m), sc=shatCoast(i,j,pv), sl=slope(i,j,pv);
            surf(t,h,Par.span(NEAR_C,FAR_C),E[0],pv,0,sl);
            surf(t,h,Par.span(NEAR_C,MID_C),E[1],pv,0,mbs);
            surf(t,h,FAR_C,E[1],pv,0,i==0?sl:p);
            surf(t,h,NEAR_C,E[2],pv,0,m);
            surf(t,h,MID_C,E[2],pv,0,mb);
            surf(t,h,FAR_C,E[2],pv,0,p);
            surf(t,h,Par.span(COAST_C,NEAR_C),E[3],pv,0,m);
            surf(t,h,Par.span(MID_C,FAR_C),E[3],pv,0,mb);
            if(pv.max<0){ surf(t,h,COAST_C,E[4],pv,0,be); surf(t,h,Par.span(NEAR_C,FAR_C),E[4],pv,0,m); }
            else surf(t,h,Par.span(COAST_C,FAR_C),E[4],pv,0,m);
            surf(t,h,COAST_C,E[5],pv,0,sc);
            surf(t,h,NEAR_C,E[5],pv,0,w);
            surf(t,h,Par.span(MID_C,FAR_C),E[5],pv,0,s);
            if(pv.max<0) surf(t,h,COAST_C,E[6],pv,0,be); else surf(t,h,COAST_C,E[6],pv,0,m);
            if(i==0) surf(t,h,Par.span(NEAR_C,FAR_C),E[6],pv,0,m);
        }}
    }
    static void low(Par pv){
        surf(FULL,FULL,COAST_C,Par.span(E[0],E[2]),pv,0,"stony_shore");
        surf(Par.span(T[1],T[2]),FULL,Par.span(NEAR_C,FAR_C),E[6],pv,0,"swamp");
        surf(Par.span(T[3],T[4]),FULL,Par.span(NEAR_C,FAR_C),E[6],pv,0,"mangrove_swamp");
        for(int i=0;i<5;i++){ Par t=T[i]; for(int j=0;j<5;j++){ Par h=H[j];
            String m=midB(i,j,pv), mb=midOrBad(i,j,pv), mbs=midOrBadOrSlope(i,j,pv), be=beach(i,j),
                   w=maybeWind(i,j,pv,m), sc=shatCoast(i,j,pv);
            surf(t,h,NEAR_C,Par.span(E[0],E[1]),pv,0,mb);
            surf(t,h,Par.span(MID_C,FAR_C),Par.span(E[0],E[1]),pv,0,mbs);
            surf(t,h,NEAR_C,Par.span(E[2],E[3]),pv,0,m);
            surf(t,h,Par.span(MID_C,FAR_C),Par.span(E[2],E[3]),pv,0,mb);
            surf(t,h,COAST_C,Par.span(E[3],E[4]),pv,0,be);
            surf(t,h,Par.span(NEAR_C,FAR_C),E[4],pv,0,m);
            surf(t,h,COAST_C,E[5],pv,0,sc);
            surf(t,h,NEAR_C,E[5],pv,0,w);
            surf(t,h,Par.span(MID_C,FAR_C),E[5],pv,0,m);
            surf(t,h,COAST_C,E[6],pv,0,be);
            if(i==0) surf(t,h,Par.span(NEAR_C,FAR_C),E[6],pv,0,m);
        }}
    }
    static void valleys(Par pv){
        surf(FROZEN,FULL,COAST_C,Par.span(E[0],E[1]),pv,0,pv.max<0?"stony_shore":"frozen_river");
        surf(UNFROZEN,FULL,COAST_C,Par.span(E[0],E[1]),pv,0,pv.max<0?"stony_shore":"river");
        surf(FROZEN,FULL,NEAR_C,Par.span(E[0],E[1]),pv,0,"frozen_river");
        surf(UNFROZEN,FULL,NEAR_C,Par.span(E[0],E[1]),pv,0,"river");
        surf(FROZEN,FULL,Par.span(COAST_C,FAR_C),Par.span(E[2],E[5]),pv,0,"frozen_river");
        surf(UNFROZEN,FULL,Par.span(COAST_C,FAR_C),Par.span(E[2],E[5]),pv,0,"river");
        surf(FROZEN,FULL,COAST_C,E[6],pv,0,"frozen_river");
        surf(UNFROZEN,FULL,COAST_C,E[6],pv,0,"river");
        surf(Par.span(T[1],T[2]),FULL,Par.span(INLAND_C,FAR_C),E[6],pv,0,"swamp");
        surf(Par.span(T[3],T[4]),FULL,Par.span(INLAND_C,FAR_C),E[6],pv,0,"mangrove_swamp");
        surf(FROZEN,FULL,Par.span(INLAND_C,FAR_C),E[6],pv,0,"frozen_river");
        for(int i=0;i<5;i++){ Par t=T[i]; for(int j=0;j<5;j++){ Par h=H[j];
            String mb=midOrBad(i,j,pv);
            surf(t,h,Par.span(MID_C,FAR_C),Par.span(E[0],E[1]),pv,0,mb);
        }}
    }
    static void underground(){
        add(FULL,FULL,Par.span(0.8F,1.0F),FULL,Par.span(0.2F,0.9F),FULL,0,"dripstone_caves");
        add(FULL,Par.span(0.7F,1.0F),FULL,FULL,Par.span(0.2F,0.9F),FULL,0,"lush_caves");
        add(FULL,FULL,FULL,Par.span(E[0],E[1]),Par.point(1.1F),FULL,0,"deep_dark");
    }

    static void buildTable(){
        // addOffCoastBiomes
        surf(FULL,FULL,MUSH_C,FULL,FULL,0,"mushroom_fields");
        for(int i=0;i<5;i++){ Par t=T[i];
            surf(t,FULL,DEEP_C,FULL,FULL,0,OCEANS[0][i]);
            surf(t,FULL,OCEAN_C,FULL,FULL,0,OCEANS[1][i]);
        }
        // addInlandBiomes
        mid(Par.span(-1.0F,-HIGH_END));
        high(Par.span(-HIGH_END,-PEAK_END));
        peaks(Par.span(-PEAK_END,-PEAK_START));
        high(Par.span(-PEAK_START,-HIGH_START));
        mid(Par.span(-HIGH_START,-LOW_START));
        low(Par.span(-LOW_START,-VALLEY_SIZE));
        valleys(Par.span(-VALLEY_SIZE,VALLEY_SIZE));
        low(Par.span(VALLEY_SIZE,LOW_START));
        mid(Par.span(LOW_START,HIGH_START));
        high(Par.span(HIGH_START,PEAK_START));
        peaks(Par.span(PEAK_START,PEAK_END));
        high(Par.span(PEAK_END,HIGH_END));
        mid(Par.span(HIGH_END,1.0F));
        underground();
    }

    static String findValue(long[] p){
        long best=pps.get(0).fitness(p); String bb=bs.get(0);
        for(int i=1;i<pps.size();i++){ long d=pps.get(i).fitness(p); if(d<best){best=d;bb=bs.get(i);} }
        return bb;
    }

    // ── main ─────────────────────────────────────────────────────────
    public static void main(String[] args) throws Exception {
        String base=args.length>0?args[0]:"../../../../../.links/minecraft_client_1.21.11/data/minecraft/worldgen";
        long seed=args.length>1?Long.parseLong(args[1]):12345L;
        McDag.dir=Path.of(base);
        McDag.random=McRef.Xoroshiro.fromSeed(seed).forkPositional();

        McDag.J settings=McDag.parse(Files.readString(McDag.dir.resolve("noise_settings").resolve("overworld.json")));
        McDag.J r=settings.get("noise_router");
        McDag.DN temp=McDag.build(r.get("temperature")), veg=McDag.build(r.get("vegetation")),
                 cont=McDag.build(r.get("continents")), eros=McDag.build(r.get("erosion")),
                 dep=McDag.build(r.get("depth")), ridg=McDag.build(r.get("ridges"));

        buildTable();
        StringBuilder out=new StringBuilder();
        out.append("table_size=").append(pps.size()).append('\n');

        // Wide grid of biome cells (quart coords) at several depths, emitting the
        // six quantized climate values and the resolved biome for each. Format:
        //   climate_i_j_k=t,h,c,e,d,w
        //   biome_i_j_k=name
        int[] cells={-400,-250,-150,-90,-50,-25,-10,-3,0,3,10,25,50,90,150,250,400};
        int[] ys={0,16,40}; // quart y (block y = 0, 64, 160)
        for(int j:ys) for(int i:cells) for(int k:cells){
            int x=i<<2, y=j<<2, z=k<<2;
            long t=q((float)temp.c(x,y,z)), h=q((float)veg.c(x,y,z)), c=q((float)cont.c(x,y,z)),
                 e=q((float)eros.c(x,y,z)), d=q((float)dep.c(x,y,z)), w=q((float)ridg.c(x,y,z));
            long[] p={t,h,c,e,d,w};
            out.append("climate_").append(i).append('_').append(j).append('_').append(k).append('=')
               .append(t).append(',').append(h).append(',').append(c).append(',')
               .append(e).append(',').append(d).append(',').append(w).append('\n');
            out.append("biome_").append(i).append('_').append(j).append('_').append(k).append('=')
               .append(findValue(p)).append('\n');
        }
        Files.writeString(Path.of("golden_biomes.txt"), out.toString());
        System.out.println("table_size="+pps.size());
        System.out.println("wrote golden_biomes.txt ("+(out.toString().split("\n").length)+" lines)");
    }
}
