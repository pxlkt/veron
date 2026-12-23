#version 450
// The water of a pool, drawn over all else that stands in the room.
layout(location=0) in vec3 at;
layout(location=1) flat in mat3 facing;
layout(location=4) in vec3 here;
layout(location=5) flat in vec4 wide;
layout(location=6) flat in vec4 rates;
layout(location=7) in vec3 wave;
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
// What surface.glsl knows a surface by, of which water has none.
vec4 n=vec4(0.),t,uv,tint;
vec2 touch;
ivec2 what;
#include "valley.glsl"
#include "room.glsl"
#include "waves.glsl"
#include "ripples.glsl"
#include "splash.glsl"
#include "surface.glsl"
#include "water.glsl"
void main(){
    color=clamp(pool(),0.,1.)*p.light.z;
}
