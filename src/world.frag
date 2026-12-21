#version 450
layout(location=0) in vec3 at;
layout(location=1) in vec3 n;
layout(location=2) in vec4 finish;
layout(location=3) flat in int material;
layout(location=0) out vec4 color;
layout(binding=0) uniform sampler2D film;
// light.w is the time of day.
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
vec4 shown(vec3 c){return vec4(clamp(c,0.,1.),1.);}
// Material indices follow the palette in world.vert and world::Material.
const int VELVET=0, LEATHER=1, CARPET=2, PANEL=3, BRASS=4, LAMP=5,
          PLASTER=7, BLACK=8, COVE=9, PIPING=10, QUILT=11, LENS=12, FLUTING=13;
layout(location=4) in vec3 relative;
layout(location=5) in vec3 localNormal;
layout(location=6) flat in vec3 localEye;
layout(location=7) flat in float seed;
#include "penthouse.glsl"
void main(){
    if(material>=DOME){
        color=shown(penthouse()*p.light.z);
        return;
    }
    vec3 N=normalize(n), base=finish.rgb;
    if(material==LENS){
        vec2 d=vec2(mod(at.x+.4,.8)-.4,at.y-1.94);
        vec3 beam=textureLod(film,vec2(.5),0.).rgb*p.light.y;
        color=shown((vec3(.12,.15,.21)+2.2*beam)*exp2(-210.*dot(d,d))*p.light.z);
        return;
    }
    if(material==LAMP || material==COVE){
        color=shown(base*(.66+.42*p.light.x)*p.light.z);
        return;
    }
    // Velvet quilting and carpet diamonds, fading out before they alias.
    if(material==QUILT || material==CARPET) {
        vec2 q=material==QUILT ? at.xy*vec2(7.8125,6.) : at.xz*vec2(4.,3.);
        vec2 d=abs(fract(vec2(q.x+q.y,q.x-q.y))-.5);
        float seam=min(d.x,d.y);
        float detail=1.-smoothstep(.08,.45,length(fwidth(q)));
        float thread=1.-smoothstep(.012,.032+fwidth(seam),seam);
        if(material==QUILT) {
            float stud=1.-smoothstep(.02,.07,length(d));
            base*=1.+detail*(.23*smoothstep(.02,.3,seam)-.33*thread-.18);
            base+=detail*stud*vec3(.32,.15,.06);
        } else {
            base+=detail*vec3(.27,.12,.035)*(thread+.8*(1.-smoothstep(.095,.115,length(d))));
        }
    }
    // Nearest wall lamp, with two fans of amber light.
    vec3 lamp=vec3(abs(at.x)-4.87,at.y-1.08-.12*at.z,mod(at.z+3.8,2.)-1.);
    float pool=1./(1.+dot(lamp*lamp,vec3(3.,1.8,13./(.45+abs(lamp.y)))));
    float cove=1./(1.+18.*abs(3.13-at.y)+3.*abs(max(abs(at.x),abs(at.z-1.))-4.2));
    float house=(.41+.15*N.y-.08*N.z)*p.light.x;
    vec3 lit=base*(house+vec3(1.,.7,.39)*(1.27*pool+.72*cove));
    if(material==PANEL || material==FLUTING) {
        float spread=.06+.45*abs(lamp.y);
        float cone=exp2(-3.*lamp.z*lamp.z/(spread*spread)-1.8*abs(lamp.y));
        lit+=vec3(.7,.32,.095)*cone*smoothstep(.17,.47,abs(lamp.y))*max(0.,1.-abs(lamp.x));
    }
    if(material==BRASS || material==PIPING) lit+=base*(.17+.13*N.y);
    if(material==PLASTER) {
        vec2 cell=at.xz*6.;
        vec3 seed=fract(sin(dot(floor(cell),vec2(55.2,33.7))+vec3(0.,3.,7.))*443.4);
        float star=seed.z;
        cell+=.78*(seed.xy-.5);
        lit+=vec3(.9,.77,.56)*smoothstep(.65,1.,star)*(1.-smoothstep(.005,.07,length(fract(cell)-.5)));
    }
    // Soft rectangular emitter. Close surfaces see the nearest part of the
    // picture. Distant surfaces converge on its centre and lose contrast.
    vec3 v=relative;
    vec2 halfSize=vec2(p.screen.w,p.orientation.w);
    vec2 local=clamp(v.xy/halfSize,-1.,1.);
    vec3 delta=vec3(.83*halfSize*local,0.)-v;
    float falloff=1./(1.+.075*dot(delta,delta));
    float wrap=max(.0,.28+.72*dot(normalize(localNormal),delta*inversesqrt(.6+dot(delta,delta))));
    vec2 uv=.5+vec2(.36,-.34)*local*sqrt(falloff);
    vec3 spill=textureLod(film,uv,0.).rgb*falloff*p.light.y;
    // A diffuse spot surrounding each lens on the dark fascia.
    if(material==BLACK && at.z>5.8){
        vec2 d=vec2(mod(at.x+.4,.8)-.4,at.y-1.94);
        lit+=4.*spill*exp2(-43.*dot(d,d));
    }
    vec3 sheen=vec3(.31+.34*max(N.y,0.));
    // Satin edges catch the screen even against the shadowed seat backs.
    if(material==LEATHER || material==QUILT || material==VELVET) {
        float rim=1.-abs(dot(N,normalize(at-p.eye.xyz)));
        sheen+=.64*rim*rim;
        lit+=vec3(.077,.028,.018)*rim*rim;
    }
    // Keep the masking around the image black. Raking light catches
    // the pile of the carpet and the folds above the footlights.
    if(material!=BLACK) lit+=spill*(base+sheen)*(.26+1.16*wrap);
    color=shown(lit*finish.a*p.light.z);
}
