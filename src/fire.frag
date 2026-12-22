#version 450
// The flames in the two bowls at Stillwater and in the cabin's stove. They are
// light in the air: each ray adds up what it goes through, over all that has
// been drawn. The mesh is the air they are in, of which this side is drawn.
layout(location=0) in vec3 at;
layout(location=1) in vec3 n;
layout(location=0) out vec4 color;
layout(binding=3) uniform sampler2D aurora;
layout(push_constant) uniform Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; } p;
#include "valley.glsl"
#include "deck.glsl"
float puffs(vec3 q){
    vec3 i=floor(q),f=fract(q);
    f=f*f*(3.-2.*f);
    vec2 a=i.xy+i.z*vec2(37.,17.),b=a+vec2(37.,17.),r=vec2(1.,0.);
    vec4 low=vec4(hash(a),hash(a+r),hash(b),hash(b+r)),high=vec4(hash(a+r.yx),hash(a+1.),hash(b+r.yx),hash(b+1.));
    vec4 m=mix(low,high,f.y);
    vec2 n=mix(m.xz,m.yw,f.x);
    return mix(n.x,n.y,f.z);
}
// How much burns at `q`, which is 1 to either side at the foot of the flames
// and 1 at the height that most of them reach.
float burning(vec3 q,float t,float side){
    // Flames are thin sheets about what has yet to burn, which rise faster the
    // higher they are, and come apart there.
    float up=q.y;
    float slow=puffs(vec3(q.x*1.1+side*9.,up*1.5-t*1.5,q.z*1.1));
    q.xz+=(vec2(slow,puffs(vec3(q.z*1.1,up*1.7-t*1.7,q.x*1.1+side*5.)))-.5)*1.7*up;
    vec3 s=vec3(q.x*2.6+side*3.,up*2.7-t*2.9,q.z*2.6);
    float lick=puffs(s)*.68+puffs(s*2.3+vec3(1.,-t*1.6,4.))*.32;
    float wide=sqrt(max(up+.04,0.))*exp2(-2.1*up)*1.75;
    float body=1.-length(q.xz)/max(wide,.05);
    float edge=body*.75+(lick-.5)*(1.1+1.5*up)-.12-.42*up*up;
    return smoothstep(0.,.10,edge)*(1.-.72*smoothstep(.10,.42,edge))*smoothstep(0.,.04,up);
}
void main(){
    vec3 v=normalize(at-p.eye.xyz);
    if(dot(normalize(n),v)>0.)discard;
    float side=sign(at.x),t=p.eye.w+side*3.7;
    bool stove=at.z>20.;
    vec3 foot=stove?vec3(2.62,-.22,39.42):FIRE*vec3(side,1.,1.)+vec3(0.,-.03,0.);
    vec3 size=stove?vec3(.13,.30,.20):vec3(.27,.82,.27);
    if(stove)t*=1.15;
    vec3 from=(p.eye.xyz-foot)/size,by=v/size;
    float sum=0.,core=0.,low=0.;
    // Where the ray is near enough to them.
    float flat_=max(dot(by.xz,by.xz),1e-4);
    float near=-dot(from.xz,by.xz)/flat_;
    vec2 off=from.xz+by.xz*near;
    float left=1.7-dot(off,off);
    vec2 ends=(vec2(.0,1.35)-from.y)/(abs(by.y)<1e-4?1e-4:by.y);
    float much=sqrt(max(left,0.)/flat_);
    float enter=max(near-much,min(ends.x,ends.y)),leave=min(near+much,max(ends.x,ends.y));
    float start=fract(52.98*fract(dot(gl_FragCoord.xy,vec2(.0671,.00584))));
    if(left>0.&&leave>enter){
        const int STEPS=16;
        float pace=(leave-enter)/float(STEPS),long_=pace*length(by);
        for(int i=0;i<STEPS;i++){
            vec3 q=from+by*(enter+(float(i)+start)*pace);
            float dense=burning(q,t,side)*long_;
            sum+=dense;
            core+=dense*max(0.,1.-1.15*q.y);
            low+=dense*exp2(-14.*q.y);
        }
    }
    // Behind the glass there are flames all through it.
    if(stove){sum*=.75;core*=.45;low=0.;}
    float bright=burns()*(.82+.18*flicker(side)/.86);
    // Thin flames are red. Where there is much of them they are yellow, and at
    // the foot nearly white.
    vec3 c=vec3(1.,.15,.010)*sum*1.6+vec3(1.,.42,.06)*sum*sum*1.1+vec3(1.,.70,.28)*core*core*1.6;
    c+=vec3(.10,.16,.55)*low*.35;
    float hides=1.-exp2(-4.*sum-1.2*core);
    if(!stove){
        // Sparks go up from it, and out on the way.
        for(float k=0.;k<9.;k++){
            float turn=t*(.23+.11*hash(vec2(k,2.)))+hash(vec2(k,side+5.)),life=fract(turn);
            vec2 dice=vec2(hash(vec2(k,floor(turn))),hash(vec2(floor(turn),k+9.)));
            float a=6.283*dice.x+life*2.5*(dice.y-.5);
            vec3 spark=vec3(cos(a),0.,sin(a))*(.05+.24*life*dice.y)+vec3(.035*sin(life*17.+k*2.),.12+1.7*life*(.45+.55*dice.x),.035*cos(life*13.+k));
            vec3 to=spark+foot-p.eye.xyz;
            float along=dot(to,v),wide=max(.0032,along*.0007);
            vec3 past=to-v*along;
            float lit=exp2(-dot(past,past)/(wide*wide))*(.0032/wide);
            c+=vec3(1.,.42,.09)*lit*5.*smoothstep(1.,.45,life)*smoothstep(0.,.08,life);
        }
    }
    c*=bright;
    c=c/(1.+.30*max(c.r,max(c.g,c.b)));
    c=sqrt(max(c,0.))*p.light.z;
    hides=max(hides*bright,.0)*p.light.z;
    color=vec4(clamp(c,0.,1.),clamp(hides,0.,1.));
}
