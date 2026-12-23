#version 450
// The rooms' meshes, as world/bake.rs writes them.
layout(location=0) in vec3 position;
layout(location=1) in vec2 picture;
layout(location=2) in vec4 normal;
layout(location=3) in vec4 along;
layout(location=4) in vec2 lit;
layout(location=5) in vec4 dye;
layout(location=6) in uvec4 make;
// Drawn twice, for its depth and then for its look, it has to be in the same
// place both times.
invariant gl_Position;
layout(location=0) out vec3 at;
// The surface's normal, and in w what a tower or a landscape differs by.
layout(location=1) out vec4 n;
// The way u grows, and in w which side v is on.
layout(location=2) out vec4 t;
// Where in the material's picture, and in that of the light.
layout(location=3) out vec4 uv;
// The root of its dye, or the color of a lamp, and how much of a metal it is.
layout(location=4) flat out vec4 tint;
// How rough, how napped.
layout(location=5) flat out vec2 touch;
// The material's picture, if it takes one, and what kind of surface it is.
layout(location=6) flat out ivec2 what;
// Which way the picture stands, and where this is from its middle: along its sides
// in halves of them, then in meters.
layout(location=7) flat out mat3 facing;
layout(location=10) out vec3 here;
// Half its width and height, and what goes into 1 of each.
layout(location=11) flat out vec4 wide;
// See rates.glsl.
layout(location=12) flat out vec4 rates;
layout(binding=5) uniform sampler2DArray colors;
layout(binding=6) uniform sampler2DArray reliefs;
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
layout(constant_id=0) const int ROOM=0;
#include "room.glsl"
#include "rates.glsl"
// Lamps, and what is far off, are of one color.
const int LAMP=1,BEACON=6;
// As in world/bake.rs.
const uint PLAIN=128u;
void main(){
    vec4 v=vec4(position,1.);
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
    at=position;
    n=normal;
    t=along;
    uv=vec4(picture,lit);
    tint=dye;
    touch=vec2(float(make.z)*2./255.,float(make.w)/255.);
    what=ivec2(make.x,make.y&~PLAIN);
    rates=rated();
    tint.rgb*=what.y<LAMP||what.y>BEACON?vec3(sqrt(8.)):dye.rgb;
    if((make.y&PLAIN)!=0u){
        vec3 spot=vec3(picture,float(what.x));
        tint.rgb*=textureLod(colors,spot,0.).rgb;
        touch.x=clamp(textureLod(reliefs,spot,0.).b*touch.x,.07,1.);
        what.x=-1;
    }
    // A world that is a file has the film on each of its parts' screens, and
    // in w which part this is in.
    vec4 screen=p.screen,turned=p.orientation;
    if(ROOM>CABIN){
        int i=int(normal.w*2.+.5);
        screen=own_screen(i);
        turned=own_turn(i);
    }
    wide=vec4(screen.w,turned.w,1./screen.w,1./turned.w);
    // Same basis as Screen::pose.
    vec3 s=sin(turned.xyz),c=cos(turned.xyz);
    vec3 x=vec3(c.x,0.,s.x),y=vec3(-s.x*s.y,c.y,c.x*s.y);
    facing=mat3(c.z*x+s.z*y,c.z*y-s.z*x,cross(x,y));
    here=(position-screen.xyz)*facing*vec3(wide.zw,1.);
}
