#version 450
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 surface;
layout(location=0) out vec3 at;
layout(location=1) out vec3 n;
layout(location=2) out vec4 finish;
layout(location=3) flat out int material;
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
// Reflectance and fabric occlusion. See Material in environment/world.rs.
const vec3 palette[]=vec3[](
    vec3(.69,.12,.19),vec3(.28,.068,.1),vec3(.23,.13,.18),
    vec3(.41,.22,.17),vec3(.94,.59,.27),vec3(1.,.8,.51),
    vec3(.68,.07,.13),vec3(.21,.18,.24),vec3(.065,.052,.071),vec3(.96,.51,.19),
    vec3(.77,.31,.13),vec3(.7,.115,.17),vec3(.9,.94,1.),vec3(.28,.125,.09));
layout(location=4) out vec3 relative;
layout(location=5) out vec3 localNormal;
layout(location=6) flat out vec3 localEye;
layout(location=7) flat out float seed;
void main(){
    vec4 v=vec4(position,1.);
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
    at=position;
    n=normalize(normal);
    material=int(surface.x);
    finish=vec4(material<14 ? palette[material] : vec3(1.),surface.y);
    // Same basis as Screen::pose, transposed into picture coordinates.
    vec3 s=sin(p.orientation.xyz), c=cos(p.orientation.xyz);
    vec3 x=vec3(c.x,0.,s.x), y=vec3(-s.x*s.y,c.y,c.x*s.y);
    mat3 basis=mat3(c.z*x+s.z*y,c.z*y-s.z*x,cross(x,y));
    relative=(position-p.screen.xyz)*basis;
    localNormal=n*basis;
    localEye=(p.eye.xyz-p.screen.xyz)*basis;
    seed=surface.y;
}
