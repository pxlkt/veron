// What the rooms' shaders agree on, along with world/light.rs, which has the
// same sky and the same walls. How light spreads through a room was worked out
// beforehand, for each kind of it by itself: see world/bake.rs.

// The room, as World counts them. The cabin is what Stillwater has of one, and
// whatever comes after it is a file.
const int CINEMA=0,PENTHOUSE=1,CABIN=2;
#include "worlds.glsl"
// Its parts that have a picture of their own all round, beside each other in
// the one there is.
int tiles(){return ROOM>CABIN?own_tiles():ROOM==CINEMA?1:ROOM==PENTHOUSE?3:2;}
// White in the pictures of light, as MOST in bake.rs.
const float MOST=6.;
const float PI=3.14159265;

// How much there is of the light of day, dusk, night and the lamps, by the
// time of day and the house lights. The cinema has its guide lights in place
// of the night. In the penthouse all are kept brighter than they are, as eyes
// see them that are used to the light of the place: `raised` in bake.rs. The
// cabin's are as bright as those of the deck it is seen from.
vec4 amounts(float time,float house){
    if(ROOM==CINEMA)return vec4(0.,0.,.7,.03+3.4*house*house);
    float day=max(0.,1.-time),night=max(0.,time-1.),dusk=1.-day-night;
    if(ROOM>CABIN)return own_amounts(vec3(day,dusk,night),house);
    if(ROOM==CABIN)return vec4(day/1.3,dusk/3.5,night/25.,1.3*(.25+1.1*house)*(1.-.8*day));
    float lamps=(.06+.80*house*house)*(.10*day+.62*dusk+.80*night);
    return vec4(day*.55,dusk*.6,night*.6,lamps*2.);
}
vec3 squared(vec3 c){return c*c;}
// Light as its pictures have it.
vec3 kept(vec3 light){return sqrt(clamp(light/MOST,0.,1.));}

// The room's picture all round: the upper half of it in a diamond, and the
// lower one folded out into the corners.
vec2 round_at(vec3 r){
    vec2 q=r.xz/(abs(r.x)+abs(r.y)+abs(r.z));
    if(r.y<0.)q=(1.-abs(q.yx))*vec2(q.x<0.?-1.:1.,q.y<0.?-1.:1.);
    return q*.5+.5;
}
vec3 round_from(vec2 uv){
    vec2 q=uv*2.-1.;
    float y=1.-abs(q.x)-abs(q.y);
    if(y<0.)q=(1.-abs(q.yx))*vec2(q.x<0.?-1.:1.,q.y<0.?-1.:1.);
    return normalize(vec3(q.x,y,q.y));
}
