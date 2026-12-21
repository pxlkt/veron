#version 450
// A rectangle standing in the world, flat or bent toward the viewer round
// its vertical axis: a window, a panel, a laser. Drawn as one strip.
layout(location=0) out vec2 uv;
layout(push_constant) uniform Params {
    // Rows: the sheet's own space, in meters, to clip space.
    vec4 clip[4];
    // Width, height, the share of a full circle the width bends, opacity.
    vec4 shape;
    // What fills it (see sheet.frag), and how far it steps toward the eye.
    vec4 look;
} p;
const float SEGMENTS=32.;
const float TAU=6.28318530718;
void main(){
    uv=vec2(float(gl_VertexIndex>>1)/SEGMENTS,float(gl_VertexIndex&1));
    vec4 v=vec4((uv.x-.5)*p.shape.x,(.5-uv.y)*p.shape.y,0.,1.);
    if(p.shape.z>0.){
        float r=p.shape.x/(TAU*p.shape.z),a=v.x/r;
        v.x=r*sin(a);
        v.z=r*(1.-cos(a));
    }
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
    // Depth runs from 1 at the eye to 0 far away. Sheets that share a plane
    // are told apart by a step in depth alone, which moves nothing on screen.
    gl_Position.z*=1.+p.look.y;
}
