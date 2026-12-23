#version 450
// One drop: it shows what is all round, as water does, and is brightest above.
layout(location=0) in vec2 on;
layout(location=1) in vec3 at;
layout(location=0) out vec4 color;
layout(binding=0) uniform sampler2D film;
layout(binding=2) uniform sampler2D lit;
layout(binding=3) uniform sampler2D way;
layout(binding=4) uniform sampler2D surround;
layout(binding=5) uniform sampler2DArray colors;
layout(binding=6) uniform sampler2DArray reliefs;
layout(binding=7) uniform sampler2D heavens;
layout(binding=8) uniform sampler2DArray ripples;
layout(binding=9) uniform sampler2D splash;
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
layout(constant_id=0) const int ROOM=0;
// What surface.glsl knows a surface by, of which a drop has none.
vec3 here=vec3(0.);
vec4 wide=vec4(1.),rates=vec4(0.);
mat3 facing=mat3(1.);
vec4 n=vec4(0.),t,uv,tint;
vec2 touch;
ivec2 what;
#include "valley.glsl"
#include "room.glsl"
#include "waves.glsl"
#include "ripples.glsl"
#include "splash.glsl"
#include "surface.glsl"
void main(){
    rates=rated();
    float off=dot(on,on);
    if(off>1.)discard;
    // As light as foam, which is drops as well.
    vec3 c=around(0,vec3(0.,1.,0.),6.)*.75+.5*around(0,vec3(0.,-1.,0.),5.)+thrown().light*strong()*.10;
    c*=1.25+.5*on.y;
    float shows=.8*(1.-off*off);
    c=c/(1.+.18*max(c.r,max(c.g,c.b)));
    color=vec4(sqrt(max(c,0.)),1.)*shows*p.light.z;
}
