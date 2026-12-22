#version 450
// The looks avatar.json can give a material: `Style` in src/avatar/folder.rs.
layout(location=0) in vec3 facing;
layout(location=1) in vec3 standing;
layout(location=2) in vec2 uv;
layout(location=3) in vec3 toward;
layout(location=0) out vec4 color;
layout(binding=0) uniform sampler2D skin;
layout(push_constant) uniform Params {
    vec4 clip[4];
    vec4 view[3];
    vec4 color;
} p;
const float TOON=1., GLOW=2., FUZZY=3., SHINY=4.;
// Light comes from above, and from ahead of them, where the screen is.
const vec3 LIGHT=vec3(.33,.86,-.39);
// What is in shadow keeps this much, and a little more of its red.
const vec3 SHADOW=vec3(.70,.64,.68);
// What something shiny has round it: a soft light above and ahead, a bright
// sky and a line of light where that meets a dark floor.
float room(vec3 way){
    float sky=.12+.38*smoothstep(-.15,.9,way.y), line=way.y*5.;
    return sky+.22*exp(-line*line)+1.1*smoothstep(.80,.97,dot(way,LIGHT));
}
void main(){
    vec4 c=texture(skin,uv);
    bool thin=p.view[1].w>1.5, holes=p.view[1].w==1. || p.view[1].w==3.;
    if(holes && c.a<.5 || !thin && !gl_FrontFacing)discard;
    vec3 v=normalize(facing), n=normalize(standing);
    // The back of something thin is lit as its front.
    if(thin && v.z<0.){v=-v;n=-n;}
    float style=p.view[0].w, key=dot(n,LIGHT)*.5+.5, edge=1.-v.z;
    vec3 light=vec3(.58+.42*key);
    if(style==TOON || style==FUZZY)light=mix(SHADOW,vec3(1.),smoothstep(.40,.50,key));
    if(style==FUZZY)light+=.35*edge*edge;
    vec3 shine=vec3(0.);
    if(style==SHINY){
        // Metal shows the room in its own color, and all of it at its edges.
        // What is black is glass.
        vec3 eye=normalize(toward);
        float seen=room(reflect(-eye,n)), rim=pow(1.-clamp(dot(n,eye),0.,1.),5.);
        light=vec3(.22+.22*key+1.1*seen);
        shine=vec3((.13+.5*rim)*seen*p.view[2].w);
    }
    light*=p.view[2].w;
    if(style==GLOW)light=vec3(1.);
    color=vec4((c.rgb*p.color.rgb*light+shine)*p.color.a,p.color.a);
}
