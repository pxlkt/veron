#version 450
// The rooms. Light is summed as light, and made a color at the very end.
layout(location=0) in vec3 at;
layout(location=1) in vec4 n;
layout(location=2) in vec4 t;
layout(location=3) in vec4 uv;
layout(location=4) flat in vec4 tint;
layout(location=5) flat in vec2 touch;
layout(location=6) flat in ivec2 what;
layout(location=7) flat in mat3 facing;
layout(location=10) in vec3 here;
layout(location=11) flat in vec4 wide;
layout(location=12) flat in vec4 rates;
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
// light: house lights, screen glow, visibility during a blink, time of day.
// eye.w is the clock, which a pool's waves go by.
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
layout(constant_id=0) const int ROOM=0;
#include "valley.glsl"
#include "room.glsl"
#include "waves.glsl"
#include "ripples.glsl"
#include "splash.glsl"
#include "surface.glsl"
void main(){
    vec3 c=surface();
    c=c/(1.+.18*max(c.r,max(c.g,c.b)));
    c=sqrt(max(c,0.))*p.light.z;
    // Dark walls have fewer steps than the eye can tell apart.
    float grain=fract(52.98*fract(dot(gl_FragCoord.xy,vec2(.0671,.00584))))-.5;
    color=vec4(c+grain/255.,1.);
}
