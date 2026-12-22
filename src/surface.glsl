// What the rooms look like. See Kind in world/finish.rs.
// The browser has shaders of their own for what is NEAR and what is FAR, and a
// LIGHT one that small GPUs have time for: without reliefs, and only metal
// shines.
const int SOLID=0,LAMP=1,GUIDE=2,SKY=3,TOWER=4,STREETS=5,BEACON=6,PRINT=7,STARS=8,LENS=9,DULL=10;

// Of day, dusk and night, the one or two there are.
vec3 timed(vec3 a,vec3 b,vec3 c){
    return p.light.w<1.?mix(a,b,p.light.w):mix(b,c,p.light.w-1.);
}
float bright(vec3 c){return dot(c,vec3(.2126,.7152,.0722));}

// How far inside the penthouse a place is, as `indoors` in world/light.rs.
float indoors(float z){return ROOM!=PENTHOUSE?0.:smoothstep(3.9,4.3,z);}
// How used the eyes are to the light inside. They take a few steps to be.
float used(){return ROOM!=PENTHOUSE?0.:smoothstep(2.6,5.2,p.eye.z);}
// Each place's light is kept as eyes see it that are used to it. The other
// side of the glass is brighter or darker than that.
float against(){
    if(ROOM!=PENTHOUSE)return 1.;
    return pow(timed(vec3(13.7),vec3(3.75),vec3(1.6)).x,.3*(used()-indoors(at.z)));
}

// ---- Outside ----

// As SUNS in world/light.rs.
const vec3 SUNS[3]=vec3[](normalize(vec3(-.5,.62,-.85)),normalize(vec3(-.72,.17,-1.)),normalize(vec3(.98,.51,-1.)));
// The air itself: what the sky is where nothing is in it.
vec3 air(vec3 r){
    float h=max(r.y,0.);
    vec3 top=timed(vec3(.10,.27,.62),vec3(.045,.060,.16),vec3(.004,.006,.017));
    vec3 low=timed(vec3(.62,.74,.86),vec3(.40,.21,.19),vec3(.045,.032,.034));
    vec3 c=mix(top,low,exp2(-timed(vec3(4.),vec3(4.6),vec3(7.)).x*h));
    float day=max(0.,1.-p.light.w),dusk=1.-abs(p.light.w-1.);
    float a=max(0.,dot(r,SUNS[0])),b=max(0.,dot(r,SUNS[1]));
    c+=day*vec3(.55,.45,.32)*pow(a,14.);
    c+=dusk*vec3(1.10,.42,.13)*(.75*pow(b,6.)+1.1*pow(b,60.));
    return c;
}
// How much of what is far off the haze lets through.
float haze(float distance){return exp2(-distance*.0021);}
vec3 sky(vec3 r){
    vec3 c=air(r);
    vec4 s=textureLod(heavens,dome(r),0.);
    float day=max(0.,1.-p.light.w),dusk=1.-abs(p.light.w-1.),night=max(0.,p.light.w-1.);
    float a=dot(r,SUNS[0]),b=dot(r,SUNS[1]),m=dot(r,SUNS[2]);
    vec3 lights=day*(vec3(12.,11.,9.)*smoothstep(.99985,.99995,a)+vec3(1.3,1.1,.8)*pow(max(a,0.),400.));
    lights+=dusk*(vec3(9.,4.6,1.5)*smoothstep(.99965,.9998,b)+vec3(1.6,.6,.16)*pow(max(b,0.),260.));
    if(p.light.w>1.){
        // Stars, few of them over a city, and the moon.
        lights+=night*s.a*s.a*vec3(.55,.60,.75)+night*s.r*vec3(.012,.012,.022);
        float face=.72+.28*noise2(r.xy*95.)*noise2(r.xz*41.+3.);
        lights+=night*(vec3(1.5,1.5,1.42)*face*smoothstep(.99955,.99965,m)+vec3(.05,.06,.08)*pow(max(m,0.),120.));
    }
    float much=s.g*timed(vec3(.86),vec3(.90),vec3(.55)).x;
    c+=lights*(1.-.9*much);
    float west=max(0.,b);
    vec3 shine=timed(vec3(1.10,1.10,1.12),vec3(.62,.26,.22),vec3(.050,.040,.046))
        +dusk*west*west*vec3(1.1,.42,.02);
    vec3 shade=timed(vec3(.50,.60,.74),vec3(.15,.105,.17),vec3(.014,.013,.020));
    return mix(c,mix(shade,shine,s.b),much);
}
// Towers: panes in frames, floors that show, and a crown of light by night.
vec3 tower(vec3 V,vec3 N){
    float style=n.w;
    float seed=floor(style*900.);
    vec2 q=vec2(at.x*abs(N.z)+at.z*abs(N.x),at.y)/vec2(1.6+1.3*style,3.3+.6*style);
    vec2 wide=fwidth(q);
    float fine=1.-smoothstep(.22,.75,max(wide.x,wide.y));
    vec2 id=floor(q);
    float room=hash(id+seed),room2=hash(id.yx+seed+71.);
    // Ribbons of glass, single windows, or glass all over with fine frames.
    vec2 edge=style<.33?vec2(.49,.30):style<.62?vec2(.33,.35):vec2(.465,.44);
    vec2 pane2=1.-smoothstep(edge-wide*.6,edge+wide*.6,abs(fract(q)-.5));
    float share=4.*edge.x*edge.y;
    float glass=mix(share,pane2.x*pane2.y,fine)*(1.-abs(N.y));
    vec3 stone=style<.33?vec3(.44,.40,.35):style<.62?vec3(.34,.22,.17):vec3(.13,.15,.17);
    stone*=.8+.4*hash(vec2(seed,3.));
    // Light on the walls, from the sky and the sun.
    vec3 toward=p.light.w<.5?SUNS[0]:p.light.w<1.5?SUNS[1]:SUNS[2];
    vec3 sun=timed(vec3(1.55,1.40,1.18),vec3(1.25,.50,.17),vec3(.012,.016,.025))*max(0.,dot(N,toward));
    vec3 soft=timed(vec3(.40,.48,.60),vec3(.15,.12,.18),vec3(.020,.019,.026))*(.75+.25*N.y);
    // Streets glow up the lowest floors by night.
    float low=exp2(-max(0.,at.y+105.)*.045);
    float on=timed(vec3(0.),vec3(.45),vec3(1.)).x;
    vec3 c=stone*(sun+soft+on*low*vec3(.30,.16,.06));
    // Panes show the sky they face, each a little askew.
    vec3 R=reflect(V,N);
    R=normalize(R+vec3(0.,.09,0.)+(vec3(room,room2,hash(id+9.))-.5)*vec3(.07,.10,.07)*fine);
    float graze=pow(1.-abs(dot(V,N)),4.);
    vec3 pane=air(vec3(R.x,abs(R.y),R.z))*(.30+.6*graze)+vec3(.004,.006,.009);
    pane+=stone*.03*soft;
    // Offices that someone is in, and blinds.
    float some=mix(.30,smoothstep(.62,.66,hash(vec2(id.y,seed)*.7)*.30+room*.80),fine);
    vec3 lamp=mix(vec3(1.,.62,.30),vec3(.72,.84,1.),step(.7,hash(vec2(seed,id.y))*.45+style*.6));
    pane+=on*some*lamp*(.20+.55*room2*room2)*.8;
    pane*=1.-.35*fine*step(.72,room2)*(1.-on*some);
    c=mix(c,pane,glass);
    return c;
}
vec3 streets(){
    vec2 block=vec2(68.,48.);
    vec2 q=at.xz/block+.5;
    vec2 curb=abs(fract(q)-.5)*block;
    vec2 pixel=fwidth(at.xz);
    float aa=max(.2,max(pixel.x,pixel.y)*.5);
    float d=min(curb.x,curb.y);
    float road=1.-smoothstep(4.-aa,4.+aa,d);
    vec2 lot=q*vec2(4.,2.);
    float style=hash(floor(lot));
    vec2 edge=abs(fract(lot)-.5)*vec2(17.,24.)-vec2(5.+3.*style,10.5-3.*style);
    float inset=max(edge.x,edge.y);
    float roof=1.-smoothstep(-aa,aa,inset);
    vec3 light=timed(vec3(1.3,1.3,1.3),vec3(.30,.20,.20),vec3(.020,.020,.028));
    vec3 ground=mix(vec3(.10,.105,.11),vec3(.24,.23,.22)*(.5+.7*style),roof*(1.-road))*light;
    float on=timed(vec3(0.),vec3(.5),vec3(1.)).x;
    float rows=.52+.48*cos((curb.x+curb.y)*.52)*(1.-smoothstep(1.,4.,aa));
    return ground+vec3(1.,.50,.17)*on*(.05*road+(.10+.45*rows)*exp2(-abs(d-3.)*1.2)/(1.+aa));
}
vec3 outside(vec3 r){
    // Behind glass there is a little less of it.
    float open=mix(1.,timed(vec3(.70),vec3(.85),vec3(1.)).x,used());
    if(what.y==SKY)return sky(r)*open;
    vec3 N=normalize(n.xyz),c;
    float far=length(at-p.eye.xyz);
    if(what.y==TOWER)c=tower(r,N);
    else if(what.y==STREETS)c=streets();
    else c=tint.rgb*timed(vec3(.4),vec3(1.2),vec3(2.2)).x;
    return mix(air(normalize(vec3(r.x,max(.012,r.y*.3),r.z))),c,haze(far))*open;
}

// ---- The film ----

// How strongly it lights the room, against the lamps and the day.
float strong(){
    if(ROOM==CINEMA)return 3.2;
    // As it falls on the deck.
    if(ROOM==CABIN)return 2.-1.5*max(0.,1.-p.light.w);
    return mix(timed(vec3(.4),vec3(1.4),vec3(1.6)).x,timed(vec3(1.8),vec3(2.6),vec3(2.6)).x,indoors(at.z));
}

// The film's light: from the nearest part of the picture where it is close,
// and from all of it farther off.
struct Thrown{vec3 light;vec3 toward;};
Thrown thrown(){
    vec2 size=vec2(p.screen.w,p.orientation.w);
    vec2 local=clamp(here.xy/size,-1.,1.);
    vec3 to=vec3(.8*size*local,0.)-here;
    float far=dot(to,to)+1e-6,near=1./(1.+.06*far);
    vec2 uv=.5+vec2(.40,-.38)*local*sqrt(near);
    Thrown c;
    c.light=squared(textureLod(film,uv,0.).rgb)*p.light.y;
    c.toward=facing*(to*inversesqrt(far));
    return c;
}
// The picture in something shiny, as sharp as that is smooth.
// `from` is from the middle of the picture, along its sides.
vec4 mirrored(vec3 from,vec3 R,float rough){
    vec3 r=R*facing;
    if(r.z>-.01||from.z<=0.)return vec4(0.);
    float far=-from.z/r.z;
    vec2 size=vec2(p.screen.w,p.orientation.w);
    vec2 hit=from.xy+r.xy*far;
    float blur=.012+rough*rough*far*1.25;
    vec2 inside=smoothstep(size+blur,size-blur,abs(hit));
    float much=inside.x*inside.y;
    if(much<=0.)return vec4(0.);
    vec2 uv=.5+clamp(hit/size,-1.,1.)*vec2(.5,-.5);
    return vec4(squared(textureLod(film,uv,0.).rgb)*p.light.y,much);
}

// ---- Inside ----

// Which part of the room a place is in: the penthouse's are the deck, the
// living room and the bedroom, and the cabin's what is outside and its room.
int part(vec3 q){
    if(ROOM==CABIN){
        float wide=abs(q.x);
        return wide<3.28&&q.z>36.72&&q.z<43.08&&q.y>-.53&&q.y<4.1-.656*wide?1:0;
    }
    return ROOM==CINEMA||q.z<4.?0:q.x<2.?1:2;
}
// Two corners of each, as walls() in world/light.rs, and where its picture all
// round was seen from, as hearts() in world/bake.rs.
vec3 floor_corner(int i){
    if(ROOM==CABIN)return i==0?vec3(-60.,-3.2,-60.):vec3(-3.2,-.5,36.8);
    return ROOM==CINEMA?vec3(-5.17,-2.4,-4.):i==0?vec3(-60.,-1.,-60.):i==1?vec3(-6.9,-1.,4.):vec3(2.1,-1.,4.);
}
vec3 roof_corner(int i){
    if(ROOM==CABIN)return i==0?vec3(60.,60.,36.7):vec3(3.2,3.4,43.);
    return ROOM==CINEMA?vec3(5.17,3.2,6.1):i==0?vec3(60.,60.,4.):i==1?vec3(1.9,2.35,10.9):vec3(6.9,2.35,10.8);
}
vec3 heart(int i){
    if(ROOM==CABIN)return i==0?vec3(0.,.9,35.4):vec3(0.,.8,39.6);
    return ROOM==CINEMA?vec3(0.,.7,.8):i==0?vec3(0.,.5,-.4):i==1?vec3(-2.5,.6,7.45):vec3(4.5,.6,7.4);
}
// A part's picture all round, as blurred as `level` says.
vec3 around(int i,vec3 r,float level){
    // None of the next one's beside it.
    float edge=min(.5,exp2(ceil(level))/float(2*textureSize(surround,0).y));
    vec2 q=clamp(round_at(r),edge,1.-edge);
    q.x=(q.x+float(i))/float(tiles());
    return squared(textureLod(surround,q,level).rgb)*MOST;
}
// The room as something shiny shows it, given that its walls are not far.
vec3 reflected(vec3 R,float rough){
    int i=part(at);
    vec3 r=R,low=floor_corner(i),high=roof_corner(i);
    if(all(greaterThan(at,low-.3))&&all(lessThan(at,high+.3))){
        vec3 over=1./(abs(R)+1e-4)*sign(R+1e-6);
        vec3 far=max((low-at)*over,(high-at)*over);
        float hit=max(0.,min(far.x,min(far.y,far.z)));
        r=at+R*hit-heart(i);
    }
    return around(i,r,.5+rough*6.5);
}
// The prints share a palette and a horizon, with different crops.
vec3 landscape(){
    vec2 q=(uv.xy-.5)*vec2(1.77,1.23);
    if(at.x<2.)q.x=-q.x-.22;
    vec2 v=vec2(q.x,-q.y);
    vec3 paper=vec3(.97,.70,.40);
    float sun=length(v-vec2(.29,.21));
    float aa=fwidth(v.y)+.002;
    paper=mix(vec3(.85,.13,.045),paper,smoothstep(.172-aa,.172+aa,sun));
    for(int i=0;i<3;i++){
        float k=float(i);
        float h=v.y+.21*k-.37*noise2(vec2(v.x*1.8,k*14.))+.085;
        paper=mix(vec3(.035,.22,.22)*(1.1-.34*k),paper,smoothstep(-aa,aa,h));
    }
    return paper*.8;
}
// Light on rough surfaces that comes from one side, and what of it they
// throw at the eye (GGX, with the usual shortcuts).
float glint(vec3 N,vec3 V,vec3 L,float rough){
    vec3 H=normalize(L-V);
    float a=rough*rough,h=max(0.,dot(N,H)),d=h*h*(a*a-1.)+1.;
    float v=max(.05,-dot(N,V)),l=max(0.,dot(N,L));
    return a*a/(4.*d*d)*l/max(.08,mix(2.*l*v,l+v,.5*a+.3));
}
vec3 solid(vec3 V){
    vec3 flatN=normalize(n.xyz);
    // Both sides of a leaf and of a curtain are seen.
    if(dot(flatN,V)>0.)flatN=-flatN;
    vec3 T=normalize(t.xyz-flatN*dot(t.xyz,flatN));
    vec3 B=cross(flatN,T)*(t.w<0.?-1.:1.);
#ifdef LIGHT
    vec3 N=flatN;
    float rough=touch.x*.6;
#else
    vec3 relief=texture(reliefs,vec3(uv.xy,float(what.x))).rgb;
    // Brushed metal has light torn to shreds, so it has less of its relief.
    vec2 slope=(relief.rg*2.-1.)*(1.-.65*tint.a);
    vec3 N=normalize(T*slope.x+B*slope.y+flatN*sqrt(max(.05,1.-dot(slope,slope))));
    float rough=clamp(relief.b*touch.x,.07,1.);
#endif
    vec3 dyed=tint.rgb*8.*squared(texture(colors,vec3(uv.xy,float(what.x))).rgb);
    if(what.y==PRINT)dyed=landscape();
    float metal=tint.a;

    vec4 on=textureLod(lit,uv.zw,0.);
    vec3 light=on.rgb*on.rgb*MOST;
    vec3 from=textureLod(way,uv.zw,0.).rgb*2.-1.;
    // How much more or less of it a slope of the relief catches.
#ifndef LIGHT
    float turned=max(0.,1.+dot(N,from))/(1.+max(-.5,dot(flatN,from)));
    light*=turned*turned;
#endif

    Thrown shown=thrown();
    float gets=on.a*on.a*MOST;
    float leans=max(0.,.35+dot(N,shown.toward))/(.35+max(.1,dot(flatN,shown.toward)));
    float much=strong();
    vec3 film=shown.light*gets*much*leans;

    vec3 c=dyed*(light+film)*(1.-metal);
    float facingEye=max(.02,-dot(N,V)),rim=1.-facingEye;
#ifdef LIGHT
    bool shines=metal>.5;
#else
    bool shines=what.y==SOLID;
#endif
    if(shines){
        vec3 base=mix(vec3(.04),dyed,metal);
        float graze=rim*rim;
        graze*=graze*rim;
        vec3 gives=base+(max(vec3(1.-rough),base)-base)*graze;
        // Smooth things under a sofa show nothing of a bright room.
        vec3 R=reflect(V,N);
        vec3 seen=reflected(R,rough);
        float shade=bright(light)+.02*bright(film);
        seen*=min(1.,3.2*shade/(bright(seen)+.6*shade+1e-5));
        c+=seen*gives*(1.-.55*rough);
        float one=length(from);
        c+=light*PI*one*one*glint(N,V,from/max(one,.01),max(rough,.24))*gives*.8;
        vec4 m=mirrored(here,R,rough);
        c+=m.rgb*m.a*gives*(1.-.6*rough)*min(1.,gets*30.)*much*.45;
    }
    // Velvet and wool are lightest where they curve away.
    float nap=touch.y;
    if(nap>0.){
        c+=nap*(light+film)*sqrt(dyed)*(.05+.30*rim*rim*rim);
    }
    return c;
}
// Fibers of light let into the ceiling, slow to twinkle.
vec3 stars(){
    vec2 q=at.xz*5.;
    vec2 id=floor(q);
    float pick=hash(id+4.);
    if(pick<.45)return vec3(0.);
    vec2 spot=fract(q)-.2-.6*vec2(hash(id+9.),hash(id-8.));
    float pixel=max(fwidth(q.x),fwidth(q.y));
    float size=.010+.012*pick*pick;
    float wide=max(size,pixel*.75);
    float twinkle=.75+.25*sin(p.eye.w*(.3+pick)+pick*90.);
    return mix(vec3(1.,.82,.58),vec3(.72,.84,1.),hash(id+31.))*exp2(-dot(spot,spot)/(wide*wide))
        *(size*size)/(wide*wide)*twinkle*pick*(.35+.8*p.light.x);
}

vec3 surface(){
    vec3 r=normalize(at-p.eye.xyz);
    vec3 c;
#ifdef FAR
    c=outside(r);
#else
#ifndef NEAR
    if(what.y>=SKY&&what.y<=BEACON)c=outside(r);
    else
#endif
    if(what.y==LAMP||what.y==GUIDE){
        // Brighter in the middle, as what is behind the shade is.
        float much=what.y==GUIDE?.75:.10+.85*p.light.x*p.light.x;
        float into=max(0.,-dot(normalize(n.xyz),r));
        c=tint.rgb*tint.rgb*much*(1.5+2.4*into);
        c+=vec3(1.,.8,.55)*much*into*into*.8;
    }else if(what.y==LENS){
        vec2 d=vec2(mod(at.x+.4,.8)-.4,at.y-1.94);
        vec3 beam=squared(textureLod(film,vec2(.5),0.).rgb)*p.light.y;
        c=(vec3(.02,.03,.05)+7.*beam)*exp2(-210.*dot(d,d));
    }else{
        c=solid(r);
        if(what.y==STARS)c+=stars();
    }
#ifndef NEAR
    if(what.y<SKY||what.y>BEACON)
#endif
    c*=against();
#endif
    if(ROOM!=PENTHOUSE||(at.z-4.)*(p.eye.z-4.)>=0.)return c;
    // Through the glass of the sliding doors, with what that reflects.
    vec3 pane=p.eye.xyz+r*((4.-p.eye.z)/r.z);
    if(abs(pane.x)>7.||pane.y<-1.||pane.y>2.44)return c;
    // The two that stand open, as OPEN in world/penthouse.rs.
    if(pane.y<1.98&&(abs(pane.x+2.)<1.||abs(pane.x-4.)<1.))return c;
    vec3 back=vec3(r.x,r.y,-r.z);
    vec3 seen=around(part(p.eye.xyz),back,2.);
    vec4 m=mirrored((pane-p.screen.xyz)*facing,back,.12);
    seen=seen*(1.-m.a)+m.rgb*m.a;
    return mix(c*vec3(.93,.96,.95),seen,.055+.75*pow(1.-abs(r.z),5.));
}
