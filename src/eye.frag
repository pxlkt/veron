#version 450
// The environment as one eye sees it: evaluated along each pixel's own ray,
// so it is as sharp as the headset, then lit like the panorama is.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 color;
layout(binding=0) uniform sampler2D film;
layout(push_constant) uniform Params {
    // The eye's axes in the desktop's frame, and the tangents of its view:
    // left, right, top, bottom.
    vec4 right, up, forward, tangents;
    float seconds;
    uint scene, previous;
    float fade, shade, glow;
    // Screen center and glow reach, in panorama UV.
    vec2 center, extent;
} p;
#include "environment.glsl"
#include "glow.glsl"
void main(){
    vec2 t=vec2(mix(p.tangents.x,p.tangents.y,uv.x),mix(p.tangents.z,p.tangents.w,uv.y));
    vec3 d=normalize(p.right.xyz*t.x+p.up.xyz*t.y+p.forward.xyz);
    vec3 c=environment(p.scene,d,p.seconds);
    if(p.fade<1.)c=mix(environment(p.previous,d,p.seconds),c,p.fade);
    c*=p.shade;
    if(p.glow>0.){
        vec2 panorama=vec2(.5+atan(d.x,-d.z)/TAU,.5-asin(clamp(d.y,-1.,1.))/PI);
        c+=screenGlow(film,panorama,p.center,p.extent,p.glow);
    }
    // A room can show through during the transition.
    color=vec4(clamp(c,0.,1.),1.)*(1.-p.right.w);
}
