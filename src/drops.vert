#version 450
// Drops that whoever splashes throws up: a small ribbon each, along the way it goes.
// There are no vertices: splash.glsl's picture says where they are.
layout(location=0) out vec2 on;
layout(location=1) out vec3 at;
layout(binding=9) uniform sampler2D splash;
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
layout(constant_id=0) const int ROOM=0;
#include "worlds.glsl"
#include "splash.glsl"
float whole(vec2 v){return dot(floor(v*255.+.5),vec2(256.,1.))/65535.;}
void main(){
    ivec2 size=textureSize(splash,0);
    int i=gl_VertexIndex/6,corner=gl_VertexIndex%6,across=size.x/3;
    ivec2 first=ivec2(i%across*3,size.y-DROP_ROWS+i/across);
    vec4 a=texelFetch(splash,first,0),b=texelFetch(splash,first+ivec2(1,0),0);
    vec3 goes=known(texelFetch(splash,first+ivec2(2,0),0)).xyz*8.;
    vec4 area=pool_area();
    vec2 q=mix(area.xy,area.zw,vec2(whole(a.rg),whole(a.ba)));
    at=vec3(q.x,mix(-1.,4.,whole(b.rg)),q.y);
    float wide=b.b*.05;
    vec3 V=normalize(at-p.eye.xyz);
    // As far as it gets while a picture is taken.
    vec3 along=goes-dot(goes,V)*V;
    float fast=length(along);
    along=fast>.05?along/fast:normalize(cross(V,vec3(1.,0.,.01)));
    on=vec2(corner==1||corner==2||corner==4?1.:-1.,corner==2||corner==4||corner==5?1.:-1.);
    at+=on.y*along*(wide+.007*fast)+on.x*cross(V,along)*wide;
    vec4 v=vec4(at,1.);
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
}
