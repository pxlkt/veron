#version 450
// The rooms' meshes, as world/bake.rs writes them.
layout(location=0) in vec3 position;
layout(location=1) in vec2 picture;
layout(location=2) in vec4 normal;
layout(location=3) in vec4 along;
layout(location=4) in vec2 lit;
layout(location=5) in vec4 dye;
layout(location=6) in uvec4 make;
layout(location=0) out vec3 at;
// The surface's normal, and in w what a tower or a landscape differs by.
layout(location=1) out vec4 n;
// The way u grows, and in w which side v is on.
layout(location=2) out vec4 t;
// Where in the material's picture, and in that of the light.
layout(location=3) out vec4 uv;
layout(location=4) flat out vec4 tint;
// How rough, how napped.
layout(location=5) flat out vec2 touch;
// The material's picture, and what kind of surface it is.
layout(location=6) flat out ivec2 what;
// Which way the picture stands, and where this is from its middle.
layout(location=7) flat out mat3 facing;
layout(location=10) out vec3 here;
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
void main(){
    vec4 v=vec4(position,1.);
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
    at=position;
    n=normal;
    t=along;
    uv=vec4(picture,lit);
    tint=vec4(dye.rgb*dye.rgb,dye.a);
    touch=vec2(float(make.z)*2./255.,float(make.w)/255.);
    what=ivec2(make.xy);
    // Same basis as Screen::pose.
    vec3 s=sin(p.orientation.xyz),c=cos(p.orientation.xyz);
    vec3 x=vec3(c.x,0.,s.x),y=vec3(-s.x*s.y,c.y,c.x*s.y);
    facing=mat3(c.z*x+s.z*y,c.z*y-s.z*x,cross(x,y));
    here=(position-p.screen.xyz)*facing;
}
