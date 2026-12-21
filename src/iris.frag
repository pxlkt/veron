#version 450
// The real world in place of the environment. Steam Link sees through pure
// green alone, which cannot fade, so it opens from straight ahead and closes
// to there.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 color;
layout(push_constant) uniform Params {
    // As eye.frag has them.
    vec4 right, up, forward, tangents;
    // 0 shut, 1 all around.
    float open;
} p;
const float PI=3.14159265, EDGE=.01;
void main(){
    vec2 t=vec2(mix(p.tangents.x,p.tangents.y,uv.x),mix(p.tangents.z,p.tangents.w,uv.y));
    vec3 d=normalize(p.right.xyz*t.x+p.up.xyz*t.y+p.forward.xyz);
    float to=p.open*(PI+2.*EDGE)-EDGE;
    float real=1.-smoothstep(to-EDGE,to+EDGE,acos(clamp(-d.z,-1.,1.)));
    color=vec4(0.,1.,0.,1.)*real;
}
