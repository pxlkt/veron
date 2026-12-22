#version 450
// The deck of Stillwater, and the water and the sky round it.
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
// What it is made of, as Material in environment/world.rs, and how open it
// lies.
layout(location=2) in vec2 surface;
// Drawn twice, for its depth and then for its look, it has to be in the same
// place both times.
invariant gl_Position;
layout(location=0) out vec3 at;
layout(location=1) out vec3 n;
layout(location=2) out float openness;
layout(location=3) flat out int material;
// From the middle of the picture, along its sides.
layout(location=4) out vec3 relative;
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
void main(){
    vec4 v=vec4(position,1.);
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
    at=position;
    n=normalize(normal);
    material=int(surface.x);
    openness=surface.y;
    // Same basis as Screen::pose, transposed into picture coordinates.
    vec3 s=sin(p.orientation.xyz), c=cos(p.orientation.xyz);
    vec3 x=vec3(c.x,0.,s.x), y=vec3(-s.x*s.y,c.y,c.x*s.y);
    relative=(position-p.screen.xyz)*mat3(c.z*x+s.z*y,c.z*y-s.z*x,cross(x,y));
}
