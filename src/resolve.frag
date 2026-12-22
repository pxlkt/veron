#version 450
// Turns the samples each pixel was drawn with into its color. Alpha says how
// much of a sample is not the window into the real world.
//
// Steam Link shows the headset's cameras where the picture is pure green. It
// takes a pixel for green by how far, in linear light, its green is above its
// red and blue: not at all up to a threshold, and from there more and more.
// What is not the window is held just under that here, once it is blended:
// two colors can blend into one greener than either.
layout(location=0) in vec2 uv;
layout(location=0) out vec4 color;
layout(input_attachment_index=0,binding=1) uniform subpassInputMS drawn;
// How far green may be above red and blue, or 0 to leave every color alone.
// Then whether what is not covered stays see-through, and how much of all
// color is gone.
layout(push_constant) uniform Params { float limit; float cut; float drained; } p;
#include "drained.glsl"
const int SAMPLES=4;
const vec3 KEY=vec3(0.,1.,0.);
vec3 guarded(vec3 c){
    float other=max(c.r,c.b);
    if(c.g<=other)return c;
    vec2 v=vec2(c.g,other);
    v=mix(pow((v+.055)/1.055,vec2(2.4)),v/12.92,lessThanEqual(v,vec2(.04045)));
    if(v.x-v.y<=p.limit)return c;
    float g=v.y+p.limit;
    return vec3(c.r,g<=.0031308 ? g*12.92 : 1.055*pow(g,1./2.4)-.055,c.b);
}
void main(){
    vec4 c=vec4(0.);
    for(int i=0;i<SAMPLES;i++)c+=subpassLoad(drawn,i);
    c/=float(SAMPLES);
    if(p.drained>0.){
        // The window's green is no color, and stays.
        vec3 real=p.limit>0. ? KEY*(1.-c.a) : vec3(0.);
        c.rgb=real+drained(max(c.rgb-real,0.),p.drained);
    }
    if(p.limit>0.){
        // Take the window's green out, and put it back once the rest is held.
        float real=1.-c.a, rest=max(c.a,1./255.);
        c.rgb=guarded(clamp((c.rgb-KEY*real)/rest,0.,1.))*rest;
        // Glass is not quite opaque, and would let a tinge of green through.
        c.rgb+=KEY*real*smoothstep(.05,.1,real);
    }
    color=vec4(c.rgb,p.cut>.5 ? c.a : 1.);
}
