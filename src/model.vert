#version 450
// A textured mesh, such as a controller's render model.
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 texcoord;
layout(location=0) out vec3 facing;
layout(location=1) out vec2 uv;
layout(push_constant) uniform Params {
    // Rows: model to clip space, then model to view directions. The last
    // carries the brightness in w.
    vec4 clip[4];
    vec4 view[3];
} p;
void main(){
    vec4 v=vec4(position,1.);
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
    facing=vec3(dot(p.view[0].xyz,normal),dot(p.view[1].xyz,normal),dot(p.view[2].xyz,normal));
    uv=texcoord;
}
