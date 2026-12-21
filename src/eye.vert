#version 450
// One triangle over the whole eye. `uv` runs from the top left.
layout(location=0) out vec2 uv;
void main(){
    uv=vec2(gl_VertexIndex&1,gl_VertexIndex>>1)*2.;
    gl_Position=vec4(uv*2.-1.,1.,1.);
}
