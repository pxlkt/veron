#version 450
// Lit from the head, so a controller reads as solid from any side.
layout(location=0) in vec3 facing;
layout(location=1) in vec2 uv;
layout(location=0) out vec4 color;
layout(binding=0) uniform sampler2D skin;
layout(push_constant) uniform Params {
    vec4 clip[4];
    vec4 view[3];
} p;
void main(){
    float light=.38+.62*max(normalize(facing).z,0.);
    color=vec4(texture(skin,uv).rgb*light*p.view[2].w,1.);
}
