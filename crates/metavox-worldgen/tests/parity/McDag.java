// End-to-end reference: builds the full overworld final_density DAG straight
// from the vanilla JSON (noise_settings/overworld.json + density_function/**
// + noise/**) and evaluates it exactly as Minecraft's NoiseChunk does, with
// trilinear interpolation realized for every "interpolated" marker.
//
// Run:  javac McDag.java && java McDag <worldgenDir> <seed>
// Prints, for a grid of columns, the surface height (topmost y with
// density > 0) and a raw density column. Asserted verbatim in Rust.
//
// Reuses the bit-exact PRNG / noise / spline implementations in McRef.java.

import java.util.*;
import java.io.*;
import java.nio.file.*;

public class McDag {

    // ── Minimal JSON parser ──────────────────────────────────────────
    static final class J {
        static final int NUL=0, BOOL=1, NUM=2, STR=3, ARR=4, OBJ=5;
        int t; boolean b; double n; String s; List<J> arr; LinkedHashMap<String,J> obj;
        boolean isNum(){ return t==NUM; }
        boolean isStr(){ return t==STR; }
        boolean isObj(){ return t==OBJ; }
        double num(){ return n; }
        long i64(){ return (long) n; }
        String str(){ return s; }
        J get(String k){ return obj.get(k); }
        List<J> arr(){ return arr; }
    }

    static String src; static int pos;
    static J parse(String text){ src=text; pos=0; J v=pv(); return v; }
    static void ws(){ while(pos<src.length() && Character.isWhitespace(src.charAt(pos))) pos++; }
    static J pv(){
        ws(); char c=src.charAt(pos);
        switch(c){
            case '{': return po();
            case '[': return pa();
            case '"': return ps();
            case 't': pos+=4; return jb(true);
            case 'f': pos+=5; return jb(false);
            case 'n': pos+=4; { J j=new J(); j.t=J.NUL; return j; }
            default:  return pn();
        }
    }
    static J jb(boolean b){ J j=new J(); j.t=J.BOOL; j.b=b; return j; }
    static J po(){
        J j=new J(); j.t=J.OBJ; j.obj=new LinkedHashMap<>();
        pos++; ws();
        if(src.charAt(pos)=='}'){ pos++; return j; }
        while(true){
            ws(); J key=ps(); ws();
            pos++; // ':'
            J val=pv();
            j.obj.put(key.s, val);
            ws();
            if(src.charAt(pos)==','){ pos++; continue; }
            if(src.charAt(pos)=='}'){ pos++; break; }
        }
        return j;
    }
    static J pa(){
        J j=new J(); j.t=J.ARR; j.arr=new ArrayList<>();
        pos++; ws();
        if(src.charAt(pos)==']'){ pos++; return j; }
        while(true){
            j.arr.add(pv()); ws();
            if(src.charAt(pos)==','){ pos++; continue; }
            if(src.charAt(pos)==']'){ pos++; break; }
        }
        return j;
    }
    static J ps(){
        StringBuilder sb=new StringBuilder();
        pos++; // opening quote
        while(src.charAt(pos)!='"'){
            char c=src.charAt(pos);
            if(c=='\\'){ pos++; char e=src.charAt(pos);
                switch(e){ case 'n': sb.append('\n'); break; case 't': sb.append('\t'); break;
                           case 'r': sb.append('\r'); break; case '"': sb.append('"'); break;
                           case '\\': sb.append('\\'); break; case '/': sb.append('/'); break;
                           case 'u': sb.append((char)Integer.parseInt(src.substring(pos+1,pos+5),16)); pos+=4; break; }
            } else sb.append(c);
            pos++;
        }
        pos++; // closing quote
        J j=new J(); j.t=J.STR; j.s=sb.toString(); return j;
    }
    static J pn(){
        int start=pos;
        while(pos<src.length() && "+-0123456789.eE".indexOf(src.charAt(pos))>=0) pos++;
        J j=new J(); j.t=J.NUM; j.n=Double.parseDouble(src.substring(start,pos)); return j;
    }

    // ── Density function nodes ───────────────────────────────────────
    interface DN { double c(int x, int y, int z); }

    static final class Const implements DN { final double v; Const(double v){this.v=v;} public double c(int x,int y,int z){ return v; } }

    // Trilinear interpolation over the global 4×8×4 cell grid — replicates
    // the Rust `Interpolated` node / NoiseChunk.NoiseInterpolator exactly.
    static final class Interp implements DN {
        final DN inner;
        final HashMap<Long,Double> cache=new HashMap<>();
        Interp(DN inner){ this.inner=inner; }
        double corner(int cx,int cy,int cz){
            long key=((long)(cx+512)<<40)|((long)(cy+512)<<20)|(long)(cz+512);
            Double d=cache.get(key);
            if(d!=null) return d;
            double v=inner.c(cx*4, cy*8, cz*4);
            cache.put(key,v);
            return v;
        }
        public double c(int x,int y,int z){
            int cx=Math.floorDiv(x,4), cy=Math.floorDiv(y,8), cz=Math.floorDiv(z,4);
            double fx=Math.floorMod(x,4)/4.0, fy=Math.floorMod(y,8)/8.0, fz=Math.floorMod(z,4)/4.0;
            double v000=corner(cx,cy,cz),   v100=corner(cx+1,cy,cz),   v010=corner(cx,cy+1,cz),   v110=corner(cx+1,cy+1,cz);
            double v001=corner(cx,cy,cz+1), v101=corner(cx+1,cy,cz+1), v011=corner(cx,cy+1,cz+1), v111=corner(cx+1,cy+1,cz+1);
            double x00=v000+fx*(v100-v000), x01=v001+fx*(v101-v001), x10=v010+fx*(v110-v010), x11=v011+fx*(v111-v011);
            double y0=x00+fy*(x10-x00), y1=x01+fy*(x11-x01);
            return y0+fz*(y1-y0);
        }
    }

    // ── Loader state ─────────────────────────────────────────────────
    static Path dir;
    static McRef.PositionalRandomFactory random;
    static final HashMap<String,McRef.NormalNoise> noises=new HashMap<>();
    static final HashMap<String,DN> dfs=new HashMap<>();

    static McRef.NoiseParams readNoiseParams(String id) throws Exception {
        String text=Files.readString(dir.resolve("noise").resolve(id+".json"));
        J v=parse(text);
        int fo=(int) v.get("firstOctave").i64();
        List<J> amps=v.get("amplitudes").arr();
        double[] a=new double[amps.size()];
        for(int i=0;i<amps.size();i++) a[i]=amps.get(i).num();
        return new McRef.NoiseParams(fo,a);
    }

    static McRef.NormalNoise getNoise(String id) throws Exception {
        String key=id.startsWith("minecraft:")?id.substring(10):id;
        McRef.NormalNoise n=noises.get(key);
        if(n!=null) return n;
        McRef.NoiseParams p=readNoiseParams(key);
        n=new McRef.NormalNoise(random.fromHashOf("minecraft:"+key), p.firstOctave(), p.amplitudes());
        noises.put(key,n);
        return n;
    }

    static DN resolveRef(String s) throws Exception {
        DN d=dfs.get(s);
        if(d!=null) return d;
        String rel=s.startsWith("minecraft:")?s.substring(10):s;
        d=loadDfFile(rel);
        dfs.put(s,d);
        return d;
    }

    static DN loadDfFile(String rel) throws Exception {
        String text=Files.readString(dir.resolve("density_function").resolve(rel+".json"));
        return build(parse(text));
    }

    static DN build(J v) throws Exception {
        if(v.isNum()) return new Const(v.num());
        if(v.isStr()) return resolveRef(v.str());
        String ty=v.get("type").str();
        switch(ty){
            case "minecraft:add": return bin(v, (a,b)->a+b);
            case "minecraft:mul": return bin(v, (a,b)->a*b);
            case "minecraft:min": return bin(v, Math::min);
            case "minecraft:max": return bin(v, Math::max);
            case "minecraft:noise": {
                McRef.NormalNoise n=getNoise(v.get("noise").str());
                double xz=v.get("xz_scale").num(), y=v.get("y_scale").num();
                return (x,yy,z)-> n.getValue(x*xz, yy*y, z*xz);
            }
            case "minecraft:shifted_noise": {
                McRef.NormalNoise n=getNoise(v.get("noise").str());
                DN sx=build(v.get("shift_x")), sy=build(v.get("shift_y")), sz=build(v.get("shift_z"));
                double xz=v.get("xz_scale").num(), y=v.get("y_scale").num();
                return (x,yy,z)-> n.getValue(x*xz+sx.c(x,yy,z), yy*y+sy.c(x,yy,z), z*xz+sz.c(x,yy,z));
            }
            case "minecraft:old_blended_noise": {
                double xz=v.get("xz_scale").num(), y=v.get("y_scale").num();
                double xzf=v.get("xz_factor").num(), yf=v.get("y_factor").num(), sm=v.get("smear_scale_multiplier").num();
                McRef.BlendedNoise bn=new McRef.BlendedNoise(random.fromHashOf("minecraft:terrain"), xz,y,xzf,yf,sm);
                return bn::compute;
            }
            case "minecraft:weird_scaled_sampler": {
                DN input=build(v.get("input"));
                McRef.NormalNoise n=getNoise(v.get("noise").str());
                String mapper=v.get("rarity_value_mapper").str();
                return (x,yy,z)->{
                    double d0=input.c(x,yy,z);
                    double d1= mapper.equals("type_1")
                        ? (d0<-0.5?0.75:(d0<0.0?1.0:(d0<0.5?1.5:2.0)))
                        : (d0<-0.75?0.5:(d0<-0.5?0.75:(d0<0.5?1.0:(d0<0.75?2.0:3.0))));
                    return d1*Math.abs(n.getValue(x/d1, yy/d1, z/d1));
                };
            }
            case "minecraft:shift_a": { McRef.NormalNoise n=getNoise(v.get("argument").str()); return (x,yy,z)-> n.getValue(x*0.25,0.0,z*0.25)*4.0; }
            case "minecraft:shift_b": { McRef.NormalNoise n=getNoise(v.get("argument").str()); return (x,yy,z)-> n.getValue(z*0.25,x*0.25,0.0)*4.0; }
            case "minecraft:y_clamped_gradient": {
                int fy=(int)v.get("from_y").i64(), ty2=(int)v.get("to_y").i64();
                double fv=v.get("from_value").num(), tv=v.get("to_value").num();
                return (x,yy,z)->{
                    double t=(yy-fy)/(double)(ty2-fy);
                    t=t<0?0:(t>1?1:t);
                    return fv+t*(tv-fv);
                };
            }
            case "minecraft:range_choice": {
                DN input=build(v.get("input"));
                double mn=v.get("min_inclusive").num(), mx=v.get("max_exclusive").num();
                DN in=build(v.get("when_in_range")), out=build(v.get("when_out_of_range"));
                return (x,yy,z)->{ double d0=input.c(x,yy,z); return (d0>=mn&&d0<mx)?in.c(x,yy,z):out.c(x,yy,z); };
            }
            case "minecraft:clamp": {
                DN input=build(v.get("input"));
                double mn=v.get("min").num(), mx=v.get("max").num();
                return (x,yy,z)->{ double d0=input.c(x,yy,z); return d0<mn?mn:Math.min(d0,mx); };
            }
            case "minecraft:interpolated": return new Interp(build(v.get("argument")));
            case "minecraft:cache_once":
            case "minecraft:cache_2d":
            case "minecraft:flat_cache": return build(v.get("argument"));
            case "minecraft:blend_alpha": return new Const(1.0);
            case "minecraft:blend_offset": return new Const(0.0);
            case "minecraft:blend_density": return build(v.get("argument"));
            case "minecraft:spline": return splineDf(buildSpline(v.get("spline")));
            case "minecraft:abs": { DN a=build(v.get("argument")); return (x,yy,z)->Math.abs(a.c(x,yy,z)); }
            case "minecraft:square": { DN a=build(v.get("argument")); return (x,yy,z)->{double d=a.c(x,yy,z); return d*d;} ; }
            case "minecraft:cube": { DN a=build(v.get("argument")); return (x,yy,z)->{double d=a.c(x,yy,z); return d*d*d;} ; }
            case "minecraft:half_negative": { DN a=build(v.get("argument")); return (x,yy,z)->{double d=a.c(x,yy,z); return d>0?d:d*0.5;} ; }
            case "minecraft:quarter_negative": { DN a=build(v.get("argument")); return (x,yy,z)->{double d=a.c(x,yy,z); return d>0?d:d*0.25;} ; }
            case "minecraft:invert": { DN a=build(v.get("argument")); return (x,yy,z)->1.0/a.c(x,yy,z); }
            case "minecraft:squeeze": { DN a=build(v.get("argument")); return (x,yy,z)->{double d0=a.c(x,yy,z); double d2=d0<-1?-1:(d0>1?1:d0); return d2/2.0-d2*d2*d2/24.0;} ; }
            case "minecraft:find_top_surface": {
                DN dens=build(v.get("density"));
                DN upper=build(v.get("upper_bound"));
                int lower=(int)v.get("lower_bound").i64();
                int cell=(int)v.get("cell_height").i64();
                return (x,yy,z)->{
                    int i=(int)Math.floor(upper.c(x,yy,z)/(double)cell)*cell;
                    if(i<=lower) return (double)lower;
                    for(int j=i;j>lower;j-=cell){ if(dens.c(x,j,z)>0.0) return (double)j; }
                    return (double)lower;
                };
            }
            default: throw new IllegalStateException("unknown type: "+ty);
        }
    }

    interface DBin { double apply(double a, double b); }
    static DN bin(J v, DBin op) throws Exception {
        DN a=build(v.get("argument1")), b=build(v.get("argument2"));
        return (x,yy,z)-> op.apply(a.c(x,yy,z), b.c(x,yy,z));
    }

    static DN splineDf(McRef.Spline s){ return (x,yy,z)-> (double) s.apply(x,yy,z); }

    static McRef.Spline buildSpline(J v) throws Exception {
        if(v.isNum()) return new McRef.SConst((float) v.num());
        DN coord=build(v.get("coordinate"));
        List<J> pts=v.get("points").arr();
        float[] locs=new float[pts.size()];
        float[] derivs=new float[pts.size()];
        McRef.Spline[] vals=new McRef.Spline[pts.size()];
        for(int i=0;i<pts.size();i++){
            J p=pts.get(i);
            locs[i]=(float) p.get("location").num();
            derivs[i]=(float) p.get("derivative").num();
            vals[i]=buildSpline(p.get("value"));
        }
        McRef.CoordFn cf=(x,yy,z)->coord.c(x,yy,z);
        return new McRef.SMulti(cf, locs, vals, derivs);
    }

    // ── main ─────────────────────────────────────────────────────────
    public static void main(String[] args) throws Exception {
        String base=args.length>0?args[0]:"../../../../../.links/minecraft_client_1.21.11/data/minecraft/worldgen";
        long seed=args.length>1?Long.parseLong(args[1]):12345L;
        dir=Path.of(base);
        random=McRef.Xoroshiro.fromSeed(seed).forkPositional();

        J settings=parse(Files.readString(dir.resolve("noise_settings").resolve("overworld.json")));
        DN finalDensity=build(settings.get("noise_router").get("final_density"));

        // Surface heights for an 8×8 grid of columns (topmost y with density>0).
        int[] cols={0,3,7,11,16,23,31,40};
        for(int cx:cols) for(int cz:cols){
            int top=-64+384-1;
            int surface=-64;
            while(top>-64){
                if(finalDensity.c(cx,top,cz)>0.0){ surface=top; break; }
                top--;
            }
            System.out.println("surf_"+cx+"_"+cz+"="+surface);
        }

        // Raw density column at (10,*,10), every 4 blocks.
        for(int y=-64;y<=316;y+=4){
            System.out.println("den_10_"+y+"_10="+finalDensity.c(10,y,10));
        }
    }
}
