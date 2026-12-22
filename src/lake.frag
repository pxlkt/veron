#version 450
// Stillwater: a deck on a mountain lake, and the film standing in the water
// before it. Light is summed as light here, and made a color at the very end.
layout(location=0) in vec3 at;
layout(location=1) in vec3 n;
layout(location=2) in float openness;
layout(location=3) flat in int material;
layout(location=4) in vec3 relative;
layout(location=0) out vec4 color;
layout(binding=0) uniform sampler2D film;
layout(binding=2) uniform sampler2D mirror;
layout(binding=3) uniform sampler2D aurora;
layout(binding=4) uniform sampler2D heavens;
layout(binding=5) uniform sampler2D land;
layout(binding=6) uniform sampler2DArray colors;
layout(binding=7) uniform sampler2DArray reliefs;
// light: house lights, screen glow, visibility during a blink, time of day.
// eye.w is the clock.
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
#include "valley.glsl"
#include "lake.glsl"
void main(){
    vec3 c=stillwater();
    c=c/(1.+.18*max(c.r,max(c.g,c.b)));
    c=sqrt(max(c,0.))*p.light.z;
    // Dark skies have fewer steps than the eye can tell apart.
    float grain=fract(52.98*fract(dot(gl_FragCoord.xy,vec2(.0671,.00584))))-.5;
    color=vec4(clamp(c+grain/255.,0.,1.),1.);
}
