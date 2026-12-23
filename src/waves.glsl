// The water of a pool, as Pool::at in world/waves.rs has it. The still water is
// at 0, and what is known of the pool comes from worlds.glsl.
const float FILM=.12;
// How far the bottom is below still water.
float pool_deep(float z){
    vec4 f=pool_floor();
    return clamp(f.y*(f.x-z),0.,f.z);
}
// How high it is at `q`, and how close to breaking, from 0 to 1.
vec2 swell(vec2 q,float tide){
    vec4 area=pool_area(),f=pool_floor(),w=pool_waves();
    float from=f.x-q.y,d=pool_deep(q.y)+FILM;
    float left=from<0.?from/sqrt(9.8*FILM)
        :2./(f.y*sqrt(9.8))*(sqrt(d)-sqrt(FILM))+max(0.,from-f.z/f.y)/sqrt(9.8*d);
    float phase=6.2831853*fract((tide+left)/w.x);
    float set=.55+.45*cos(6.2831853*(tide+left)/w.y);
    float steep=1.-smoothstep(.2,1.2,d);
    float high=f.w*set*sqrt(sqrt((f.z+FILM)/d)),most=.4*d,near=high/most;
    high/=sqrt(1.+near*near);
    float across=1.+.25*cos(9.42477796*(q.x-area.x)/(area.z-area.x));
    float shape=cos(phase)*across+.22*steep*sin(2.*phase)+(.1+.15*steep)*cos(2.*phase);
    return vec2(high*shape,smoothstep(.55,1.3,near)*steep*smoothstep(.1,.9,shape));
}
