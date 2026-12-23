#version 450
// The water of a pool: a flat net over it, which waves.glsl lifts.
layout(location=0) in vec3 position;
layout(location=0) out vec3 at;
layout(location=1) flat out mat3 facing;
layout(location=4) out vec3 here;
layout(location=5) flat out vec4 wide;
layout(location=6) flat out vec4 rates;
// The slope of its waves along x and z, and how close they are to breaking.
layout(location=7) out vec3 wave;
layout(binding=9) uniform sampler2D splash;
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
layout(constant_id=0) const int ROOM=0;
#include "room.glsl"
#include "rates.glsl"
#include "waves.glsl"
#include "splash.glsl"
void main(){
    at=position;
    rates=rated();
    const float E=.05;
    vec2 now=swell(at.xz,p.eye.w);
    at.y=now.x+stirred(at.xz).x;
    wave=vec3(vec2(swell(at.xz+vec2(E,0.),p.eye.w).x,swell(at.xz+vec2(0.,E),p.eye.w).x)-now.x,now.y*E)/E;
    vec4 v=vec4(at,1.);
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
    vec4 screen=own_screen(0),turned=own_turn(0);
    wide=vec4(screen.w,turned.w,1./screen.w,1./turned.w);
    // Same basis as Screen::pose.
    vec3 s=sin(turned.xyz),c=cos(turned.xyz);
    vec3 x=vec3(c.x,0.,s.x),y=vec3(-s.x*s.y,c.y,c.x*s.y);
    facing=mat3(c.z*x+s.z*y,c.z*y-s.z*x,cross(x,y));
    here=(at-screen.xyz)*facing*vec3(wide.zw,1.);
}
