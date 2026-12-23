#version 450
layout(location=0) in vec2 uv;
layout(location=0) out vec4 color;
layout(binding=0) uniform sampler2D picture;
layout(push_constant) uniform Params {
    vec4 clip[4];
    // Width, height, curve, opacity.
    vec4 shape;
    // What fills it, and its step toward the eye (see sheet.vert).
    vec4 look;
} p;
const vec3 KEY=vec3(0.,1.,0.);
// The corners of the window into the real world, in meters.
const float CORNER=.018;
void main(){
    float a;
    if(p.look.x<.5){
        // A premultiplied picture.
        // One on a small screen far off has many pixels in one of ours, which
        // would flicker as the head moves.
        vec2 wide=fwidth(uv);
        ivec2 n=clamp(ivec2(wide*vec2(textureSize(picture,0))*.5+.5),1,4);
        color=vec4(0.);
        for(int j=0;j<n.y;j++)for(int i=0;i<n.x;i++)
            color+=textureLod(picture,uv+wide*((vec2(i,j)+.5)/vec2(n)-.5),0.);
        color*=p.shape.w/float(n.x*n.y);
        a=color.a;
    }else if(p.look.x<2.5){
        if(p.look.x<1.5){
            // A laser: a soft ribbon that fades toward its far end.
            a=(.25-abs(uv.x-.5))*3.28*(1.-uv.y);
        }else{
            // Its tip: a disc.
            a=(.5-length(uv-.5))*32.;
        }
        a=clamp(a,0.,1.)*p.shape.w;
        color=vec4(a);
    }else{
        // The window into the real world, or what a screenshot has there.
        vec2 q=abs(uv-.5)*p.shape.xy-.5*p.shape.xy+CORNER;
        float out_=length(max(q,0.))+min(max(q.x,q.y),0.)-CORNER;
        a=clamp(.5-out_/max(fwidth(out_),1e-6),0.,1.)*p.shape.w;
        color=vec4(p.look.x<3.5 ? KEY : vec3(.055,.047,.075),1.)*a;
    }
    // Nothing of the picture here: leave what is behind, depth included.
    if(a<1./510.)discard;
}
