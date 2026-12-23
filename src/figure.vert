#version 450
// Someone in their avatar: a mesh that up to four bones move each vertex of.
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 texcoord;
layout(location=3) in uvec4 joints;
layout(location=4) in vec4 weights;
layout(location=0) out vec3 facing;
layout(location=1) out vec3 standing;
layout(location=2) out vec2 uv;
layout(location=3) out vec3 toward;
layout(std140,binding=10) uniform Bones {
    // Three rows for each: from the model at rest to where they stand.
    vec4 rows[768];
};
layout(push_constant) uniform Params {
    // Rows: from where they stand to clip space, then to view directions.
    // Those carry the style, 1 for holes plus 2 for what is thin, and the
    // brightness.
    vec4 clip[4];
    vec4 view[3];
    // The material's color, and how solid it is.
    vec4 color;
} p;
void main(){
    vec4 rest=vec4(position,1.);
    vec3 at=vec3(0.), n=vec3(0.);
    for(int i=0;i<4;i++){
        int b=int(joints[i])*3;
        at+=weights[i]*vec3(dot(rows[b],rest),dot(rows[b+1],rest),dot(rows[b+2],rest));
        n+=weights[i]*vec3(dot(rows[b].xyz,normal),dot(rows[b+1].xyz,normal),dot(rows[b+2].xyz,normal));
    }
    vec4 v=vec4(at,1.);
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
    facing=vec3(dot(p.view[0].xyz,n),dot(p.view[1].xyz,n),dot(p.view[2].xyz,n));
    standing=n;
    // The eye is where clip space has no place across, up or ahead.
    vec3 a=p.clip[0].xyz, b=p.clip[1].xyz, c=p.clip[3].xyz, bc=cross(b,c);
    toward=-(p.clip[0].w*bc+p.clip[1].w*cross(c,a)+p.clip[3].w*cross(a,b))/dot(a,bc)-at;
    uv=texcoord;
}
