// See world::Material.
const int DOME=14,TEAK=17,METAL=18,STONE=19,LINEN=20,LED=23,SLATS=25,BEZEL=26,
          BRONZE=31,THROW=35,PILLOW=37,WATER=38,FLAME=39,BEAM=41,PLANK=42,BENT=43;
// Which of the rooms' materials that is, as MADE in environment/valley.rs.
const int DECK=0,WALNUT=1,FLAX=2,HERRINGBONE=3,ROCK=4,BRUSHED=5;
#include "deck.glsl"

// The air itself: what the sky is where nothing is in it.
vec3 air(vec3 r){
    float h=max(r.y,0.);
    vec3 top=timed(vec3(.055,.17,.46),vec3(.030,.048,.135),vec3(.0022,.0046,.0145));
    vec3 low=timed(vec3(.50,.66,.82),vec3(.205,.135,.215),vec3(.0125,.0225,.041));
    vec3 fall=timed(vec3(5.),vec3(4.6),vec3(4.2));
    if(dusk()<=0.)return mix(top,low,exp2(-fall*h));
    // It is warmer and clears sooner toward where the sun goes down.
    float west=.5+.5*dot(r.xz,normalize(SUN.xz))*inversesqrt(max(dot(r.xz,r.xz),1e-6));
    west*=west*dusk();
    low+=west*(vec3(.78,.31,.115)-vec3(.205,.135,.215));
    fall+=west*(vec3(5.2,5.8,6.6)-4.6);
    float d=max(0.,dot(r,SUN));
    return mix(top,low,exp2(-fall*h))+dusk()*vec3(1.,.36,.09)*(.55*pow(d,90.)+.24*pow(d,9.));
}
// Now and then, a shooting star.
float meteor(vec3 r){
    float turn=p.eye.w/41.,k=floor(turn),t=(turn-k)*41.;
    if(t>1.3)return 0.;
    float a=6.28*hash(vec2(k,3.));
    vec3 from=normalize(vec3(cos(a),.75+hash(vec2(k,8.)),sin(a)));
    vec3 way=normalize(cross(from,vec3(hash(vec2(k,5.))-.5,1.,hash(vec2(k,6.))-.5)));
    vec3 off=r-from;
    float along=dot(off,way)-t*.55+.05,side=length(off-way*dot(off,way));
    float tail=smoothstep(-.17,0.,along)*(1.-smoothstep(0.,.004,along));
    return 2.4*tail*tail*exp2(-side*side*1.6e6)*smoothstep(0.,.2,t)*smoothstep(1.3,.7,t);
}
// Where a ray goes: round from straight ahead, unless it is over the land,
// and its slope.
vec2 bearing(vec3 r){
    float slope=r.y*inversesqrt(max(dot(r.xz,r.xz),1e-8));
    return vec2(slope<SLOPES.y?atan(r.x,-r.z):0.,slope);
}
// The light in the sky this far above where a ray goes.
vec3 over(vec3 r,float rise){
    return squared(textureLod(aurora,dome(normalize(vec3(r.x,rise,r.z))),0.));
}
// Everything beyond the lake, along a ray.
vec3 beyond(vec3 r,vec2 way){
    vec2 up=dome(r);
    vec4 g=way.y<SLOPES.y?textureLod(land,around(way),0.):vec4(0.);
    vec3 c=air(r);
    // Land covers all of a pixel from .6 up. Less is an edge, partly sky.
    float cover=min(1.,g.a/.6),open=1.-cover;
    if(open>0.){
        vec4 s=textureLod(heavens,up,0.);
        vec3 glow=vec3(0.),lights=(night()+.12*dusk())*s.a*s.a*vec3(1.25,1.35,1.6);
        if(p.light.w>0.)glow=squared(textureLod(aurora,up,0.))*timed(vec3(0.),vec3(.34),vec3(1.));
        if(p.light.w>1.){
            // The moon, behind whoever watches.
            lights+=night()*(s.r*vec3(.050,.048,.080)+s.r*s.r*vec3(.150,.105,.095)+meteor(r));
            float d=dot(r,HIGH);
            if(d>.94)lights+=night()*(vec3(.95,1.,1.05)*smoothstep(.99965,.99978,d)+vec3(.035,.05,.075)*pow(d,160.));
        }else{
            float d=dot(r,HIGH);
            if(d>.94)lights+=day()*(vec3(9.,8.,6.)*smoothstep(.99965,.99985,d)+vec3(.8,.7,.5)*pow(d,300.));
        }
        float much=s.g*timed(vec3(.75),vec3(.88),vec3(.55)).x;
        c+=(lights+glow)*(1.-.8*much)*open;
        float west=max(0.,dot(r,SUN));
        vec3 lit=timed(vec3(.98,1.,1.05),vec3(.60,.20,.20),vec3(.020,.029,.047))
            +dusk()*west*west*vec3(.75,.32,-.03);
        vec3 shade=timed(vec3(.55,.66,.80),vec3(.115,.085,.16),vec3(.005,.008,.0155));
        c=mix(c,mix(shade,lit,s.b)+glow*.35,much*(1.-night()*.35)*open);
    }
    if(g.a>0.){
        vec3 back=squared(g);
        float clear=max(0.,(g.a-.35*cover)/.65);
        // The mountains stand in the light of the whole sky above them.
        vec3 sky=timed(vec3(.42,.56,.82),vec3(.145,.12,.215),vec3(.0085,.0135,.027))
            +over(r,.75)*timed(vec3(0.),vec3(.08),vec3(.30));
        vec3 ground=back.r*dusk()*vec3(3.3,1.02,.38)
            +back.g*timed(vec3(1.45,1.36,1.2),vec3(.08,.07,.13),vec3(.062,.082,.125))
            +back.b*sky;
        // Firs are green and rock is brown, where there is little light to tell.
        ground*=mix(vec3(.72,1.,.74),vec3(1.),smoothstep(.004,.12,back.b));
        c=c*(1.-clear)+ground;
    }
    return c;
}
// Mist on the far water, lit by the sky and the film.
vec4 mist(vec3 r,vec2 way){
    // No more than a step of the picture is left of it up here.
    if(way.y>.2)return vec4(0.);
    // Wisps far longer than they are high, drifting along the shore.
    float t=p.eye.w*.012;
    vec2 q=vec2(way.x*3.,way.y*46.);
    float bank=noise2(q+vec2(t,0.))*.6+noise2(q*vec2(2.7,2.1)+vec2(-t*1.6,3.))*.4;
    // It wraps behind the viewer, where the two ends are made to meet.
    bank=mix(bank,.5,smoothstep(2.7,3.14,abs(way.x)));
    float much=exp2(-46.*abs(way.y-.004))*(.35+.65*smoothstep(.25,.8,bank));
    vec3 c=timed(vec3(.62,.72,.82),vec3(.36,.22,.25),vec3(.020,.032,.050));
    c+=over(r,.5)*timed(vec3(0.),vec3(.06),vec3(.16));
    return vec4(c,much*timed(vec3(.35),vec3(.5),vec3(.62)).x);
}
vec3 scenery(vec3 r){
    vec2 way=bearing(r);
    vec4 m=mist(r,way);
    return mix(beyond(r,way),m.rgb,m.a);
}

// Slope of the water. Long lazy swells carry ripples that come and go in
// patches, and what is finer than a pixel is left out.
vec2 ripples(vec2 q,float distance){
    float t=p.eye.w;
    float fine=distance*distance*.00028;
    vec2 slope=vec2(0.),dir=vec2(.8,.6);
    float wave=3.1,size=.0062,bend=0.;
    float gust=noise2(q*.043+vec2(t*.021,-t*.013));
    float calm=mix(.35,1.5,smoothstep(.3,.8,gust));
    for(int i=0;i<7;i++){
        float k=6.2831853/wave;
        float phase=dot(dir,q)*k+t*sqrt(9.8*k)*.55+bend;
        float c=cos(phase);
        float seen=exp2(-fine*fine*k*k*.6);
        slope+=dir*c*size*seen;
        bend+=.8*sin(phase)+1.3;
        dir=vec2(dir.x*-.5748-dir.y*.8183,dir.x*.8183-dir.y*.5748);
        wave*=.655;
        size*=i<3?1.12:.93;
    }
    return slope*calm;
}
// The picture, seen from a point on the water. In a: how much of the ray
// the screen takes.
vec4 filmed(vec3 from,vec3 r){
    float ahead=from.z-p.screen.z;
    if(r.z>-.01||ahead<0.)return vec4(0.);
    vec2 hit=from.xy+r.xy*(ahead/-r.z)-p.screen.xy;
    vec2 size=vec2(p.screen.w,p.orientation.w);
    vec2 edge=abs(hit)-size;
    float soft=.03+.012*ahead;
    float reach=.16+soft;
    if(edge.x>reach||hit.y-size.y>reach)return vec4(0.);
    float slab=(1.-smoothstep(.10,.16+soft,edge.x))*(1.-smoothstep(.10,.16+soft,hit.y-size.y));
    vec2 inside=1.-smoothstep(-soft,soft*.4,edge);
    vec2 uv=.5+hit/size*vec2(.5,-.5);
    vec3 c=textureLod(mirror,uv,0.).rgb*.5
        +textureLod(mirror,uv+vec2(0.,.022),0.).rgb*.25+textureLod(mirror,uv-vec2(0.,.022),0.).rgb*.25;
    return vec4(c*c*inside.x*inside.y,slab);
}
// How near a ray passes to a light, as the streak it leaves on the water.
float streak(vec3 from,vec3 r,vec3 light,float size){
    vec3 to=light-from;
    float along=max(dot(to,r),0.);
    vec3 off=to-r*along;
    return exp2(-dot(off,off)/(size*size));
}
// The cabin in the water, as a dark block with some light in it. In a: how much
// of the ray it takes.
vec4 housed(vec3 from,vec3 r){
    vec3 over=1./(r+1e-5);
    vec3 a=(vec3(-3.6,-.75,34.4)-from)*over,b=(vec3(3.6,2.9,43.4)-from)*over;
    vec3 enter=min(a,b),leave=max(a,b);
    float near=max(max(enter.x,enter.y),max(enter.z,0.));
    float far=min(leave.x,min(leave.y,leave.z));
    vec3 c=timed(vec3(.085,.070,.058),vec3(.110,.052,.034),vec3(.0045,.0050,.0062))+WARM*lamps()*.05;
    return vec4(c,smoothstep(0.,1.2,far-near));
}
vec3 water(vec3 from){
    vec3 v=from-p.eye.xyz;
    float d=length(v);
    v/=d;
    vec2 slope=ripples(from.xz,d);
    vec3 N=normalize(vec3(-slope.x,1.,-slope.y));
    vec3 r=reflect(v,N);
    r.y=max(abs(r.y),.0015);
    r=normalize(r);
    float graze=1.-max(0.,-dot(v,N));
    float fresnel=.035+.965*pow(graze,3.6);
    vec3 c=scenery(r);
    vec4 shown=filmed(from,r);
    c=mix(c,vec3(.0012,.0015,.002),shown.a)+shown.rgb*1.4;
    for(float side=-1.;side<2.;side+=2.){
        vec3 fire=FIRE*vec3(side,1.,1.)+vec3(0.,.25,0.);
        float seen=streak(from,r,fire,.34);
        if(seen>.0001)c+=WARM*4.2*lamps()*flicker(side)*seen;
    }
    if(from.z>9.){
        vec4 house=housed(from,r);
        c=mix(c,house.rgb,house.a);
        for(float k=0.;k<3.;k++)
            c+=WARM*2.2*lamps()*streak(from,r,vec3(mix(-.8,.8,mod(k,2.)),.34,14.+9.*k),.17);
        c+=WARM*.9*lamps()*streak(from,r,vec3(0.,.9,36.6),.9);
    }
    vec3 deep=timed(vec3(.012,.055,.075),vec3(.006,.013,.024),vec3(.0010,.0026,.0043));
    // Light goes into the water below the picture and beside the fires.
    float near=1./(1.+.05*dot(relative,relative));
    deep+=squared(textureLod(film,vec2(.5+.4*clamp(relative.x/p.screen.w,-1.,1.),.7),0.))*p.light.y*near*.05;
    c=mix(deep,c,fresnel);
    // Under the brim of the deck it is dark but for the strip along it.
    float rim=length(from.xz-vec2(0.,3.9))-7.9;
    c*=.35+.65*smoothstep(-.6,1.6,rim);
    c+=WARM*lamps()*.055*exp2(-1.5*max(rim,0.))*(1.+14.*(slope.x+slope.y));
    // The land's foot lies on this side of the horizon.
    if(v.y>-.03){
        vec2 way=bearing(v);
        vec4 g=textureLod(land,around(way),0.);
        c=mix(c,beyond(v,way),min(1.,g.a/.6));
        vec4 m=mist(v,way);
        c=mix(c,m.rgb,m.a);
    }
    return c;
}
// What is behind something see-through: the lake, or what is beyond it.
vec3 behind(vec3 v){
    if(v.y>-.0004)return scenery(v);
    return water(p.eye.xyz+v*((LAKE-p.eye.y)/v.y));
}
float smoke(vec3 q){
    return mix(noise2(q.xy+q.z*1.7),noise2(q.zy+q.x*1.3+5.),.5);
}
// Stones in the bowl, `q` from its middle, that glow where they lie on the
// embers under them.
vec3 embers(vec2 q,float side){
    vec2 cell=q*17.+side*7.,id=floor(cell);
    vec3 near=vec3(9.,9.,0.);
    vec2 to=vec2(0.);
    for(int k=0;k<9;k++){
        vec2 at=id+vec2(k%3-1,k/3-1);
        vec2 d=at+.5+.7*(vec2(hash(at+3.),hash(at-5.))-.5)-cell;
        float far=dot(d,d);
        if(far<near.x){near=vec3(far,near.x,hash(at+11.));to=d;}
        else if(far<near.y)near.y=far;
    }
    float gap=sqrt(near.y)-sqrt(near.x);
    // Each is round, and catches what light there is from above.
    vec3 N=normalize(vec3(-to.x,.75,-to.y));
    vec3 sky=timed(vec3(.42,.52,.66),vec3(.17,.10,.12),vec3(.0062,.0095,.0165))*(.5+.5*N.y)
        +timed(vec3(1.5,1.38,1.15),vec3(.20,.06,.02),vec3(.030,.040,.060))*max(0.,dot(N,HIGH));
    vec3 c=(.035+.045*near.z)*sky*smoothstep(0.,.3,gap);
    float t=p.eye.w,much=exp2(-7.*dot(q,q)*7.);
    float glow=(1.-smoothstep(.02,.42,gap))*(.7+.3*sin(t*1.7+near.z*6.3+q.x*9.));
    c+=(vec3(1.,.26,.035)*glow*2.6+vec3(1.,.36,.07)*.16*(.4+.6*N.y))*much*lamps()*min(1.,lamps()*1.6);
    return c*(1.-.7*smoothstep(.12,.17,dot(q,q)));
}
// Flames in a column over a bowl, summed along the ray through it.
vec3 flame(){
    float side=sign(at.x),t=p.eye.w;
    vec3 v=normalize(at-p.eye.xyz);
    vec3 from=p.eye.xyz-FIRE*vec3(side,1.,1.);
    // What goes in over the lip of the bowl ends on the stones, or on the far
    // side of the lip.
    vec2 lip=from.xz+v.xz*((.010-from.y)/v.y),bed=from.xz+v.xz*((-.012-from.y)/v.y);
    vec3 c;
    if(v.y>=0.||dot(lip,lip)>.2134)c=behind(v);
    else if(dot(bed,bed)<.176)c=embers(bed,side);
    else{
        vec3 to=vec3(lip.x,.01,lip.y);
        c=vec3(.105,.100,.096)*lighted(FIRE*vec3(side,1.,1.)+to,normalize(vec3(-lip.x,.45,-lip.y)));
    }
    float near=-dot(from.xz,v.xz)/dot(v.xz,v.xz);
    vec2 by=from.xz+v.xz*near;
    if(dot(by,by)>.11)return c;
    float sum=0.,core=0.;
    const int STEPS=9;
    // Steps that start elsewhere in each pixel do not show as layers.
    float start=fract(52.98*fract(dot(gl_FragCoord.xy,vec2(.0671,.00584))))-4.5;
    for(int i=0;i<STEPS;i++){
        vec3 q=from+v*(near+(float(i)+start)*.075);
        float up=q.y/.56;
        if(up<0.||up>1.)continue;
        vec3 swirl=vec3(q.x*5.2+side*9.,q.y*4.3-t*2.6,q.z*5.2);
        float lick=smoke(swirl)*.65+smoke(swirl*2.1+vec3(0.,-t*1.9,3.))*.35;
        float wide=.30*pow(1.-up,.75)*(.45+up*1.3*(1.-up)+.6*lick);
        float r=length(q.xz+vec2(lick-.5,.5-lick)*.22*up);
        float dense=smoothstep(wide,wide*.35,r)*smoothstep(.95,.2,up-.55*(lick-.5))*smoothstep(0.,.14,up);
        sum+=dense;
        core+=dense*dense*(1.-up);
    }
    float much=lamps()*flicker(side)*min(1.,lamps()*1.3);
    return c+(vec3(1.,.30,.045)*sum*.42+vec3(1.,.72,.30)*core*.42)*much;
}
float seam(float distance,float width){
    float pixel=max(.0005,fwidth(distance));
    return (1.-smoothstep(width*.5,width+pixel,abs(distance)))*min(1.,width/pixel);
}
// What a surface is made of where it is seen: its color, and the way it faces
// there with its relief.
struct Made{vec3 dye;vec3 N;};
// `uv` is in meters along `T` and `B`, which one picture has `tile` of.
Made made(int layer,float tile,vec2 uv,vec3 T,vec3 B,vec3 N){
    vec3 at=vec3(uv/tile,float(layer));
    vec3 c=texture(colors,at).rgb;
    vec2 slope=texture(reliefs,at).rg*2.-1.;
    return Made(c*c*8.,normalize(T*slope.x+B*slope.y+N*sqrt(max(.05,1.-dot(slope,slope)))));
}
const vec3 X=vec3(1.,0.,0.),Y=vec3(0.,1.,0.),Z=vec3(0.,0.,1.);
// Each side of a thing has the picture straight on, with its grain along z, or
// `across` along x, and up what stands.
Made faced(int layer,float tile,vec3 N,bool across,vec2 off){
    vec3 a=abs(N);
    if(a.y>max(a.x,a.z)){
        if(across)return made(layer,tile,at.xz+off,X,Z,N);
        return made(layer,tile,at.zx+off,Z,X,N);
    }
    if(a.x>a.z)return made(layer,tile,at.zy+off,Z,Y,N);
    return made(layer,tile,at.xy+off,X,Y,N);
}
Made upright(int layer,float tile,vec3 N){
    vec3 a=abs(N);
    if(a.y>max(a.x,a.z))return made(layer,tile,at.xz,X,Z,N);
    // No two boards beside each other are of one piece.
    vec2 off=floor((at.xz+at.zx*.37)*5.)*.31;
    if(a.x>a.z)return made(layer,tile,at.yz+off,Y,Z,N);
    return made(layer,tile,at.yx+off,Y,X,N);
}
// Boards that follow the rim of the deck.
Made bent(vec3 N){
    vec2 q=at.xz-vec2(0.,3.9);
    float r=length(q);
    vec3 out_=vec3(q.x,0.,q.y)/r,round_=vec3(out_.z,0.,-out_.x);
    float along=atan(q.x,-q.y)*6.;
    if(abs(N.y)<.7){
        float board=floor(at.y/.14);
        Made m=made(WALNUT,.9,vec2(along,at.y)+hash(vec2(board,5.))*3.,-round_,Y,N);
        m.dye*=1.-.8*seam((fract(at.y/.14)-.5)*.14-.07,.004);
        return m;
    }
    float board=floor(r/.145);
    Made m=made(WALNUT,1.1,vec2(along,r)+hash(vec2(board,9.))*3.,-round_,out_,N);
    float into=abs(fract(r/.145)-.5)-.5;
    m.dye*=(1.-.85*seam(into*.145,.005))*(.85+.3*hash(vec2(board,2.)));
    return m;
}
// Boards laid across the jetty and what else is narrow.
Made planks(vec3 N){
    if(N.y<.7||at.z<10.)return faced(WALNUT,.9,N,true,vec2(0.,floor(at.z*9.)*.37));
    const float WIDE=.145;
    float board=floor(at.z/WIDE),id=hash(vec2(board,31.));
    // One of the 27 boards that the picture has beside each other.
    Made m=made(DECK,1.,vec2((floor(id*27.)+fract(at.z/WIDE))/27.,at.x*.27+id*7.),Z,X,N);
    float into=abs(fract(at.z/WIDE)-.5)-.5;
    m.dye*=(1.-.9*seam(into*WIDE,.006))*(.8+.4*hash(vec2(board,7.)));
    return m;
}
vec3 stillwater(){
    vec3 v=normalize(at-p.eye.xyz);
    if(material==DOME)return scenery(v);
    if(material==WATER)return water(at);
    if(material==FLAME)return flame();
    if(material==LED)return WARM*(1.15*lamps()+.05)*(.7+.45*abs(dot(normalize(n),v)));
    vec3 N=normalize(n);
    if(dot(N,v)>0.)N=-N;
    float rim=1.-max(0.,-dot(N,v)),ao=openness;
    float gloss=0.,nap=0.;
    vec3 dye=vec3(.0035);
    Made m=Made(vec3(1.),N);
    if(material==TEAK){
        dye=vec3(.330,.158,.074);
        gloss=.05;
        if(N.y>.7)m=made(DECK,2.3,at.xz,X,Z,N);
        else m=faced(WALNUT,.9,N,false,vec2(0.));
    }else if(material==BENT){dye=vec3(.270,.130,.062);gloss=.05;m=bent(N);}
    else if(material==PLANK){dye=vec3(.290,.140,.067);gloss=.05;m=planks(N);}
    else if(material==BEAM){dye=vec3(.250,.120,.057);gloss=.05;m=faced(WALNUT,.9,N,false,vec2(0.));}
    else if(material==SLATS){dye=vec3(.240,.116,.055);gloss=.03;m=upright(WALNUT,1.4,N);}
    else if(material==STONE){dye=vec3(.105,.100,.096);m=faced(ROCK,1.1,N,false,vec2(0.));}
    else if(material==METAL){dye=vec3(.028);gloss=.12;m=faced(BRUSHED,.42,N,false,vec2(0.));}
    else if(material==BRONZE){dye=vec3(.50,.29,.13);gloss=1.;m=faced(BRUSHED,.42,N,false,vec2(0.));}
    else if(material==LINEN){dye=vec3(.42,.38,.33);nap=.25;m=faced(FLAX,.36,N,false,vec2(0.));}
    else if(material==PILLOW){dye=vec3(.47,.185,.068);nap=.3;m=faced(FLAX,.30,N,true,vec2(0.));}
    else if(material==THROW){
        dye=vec3(.040,.125,.150);
        nap=.4;
        m=faced(HERRINGBONE,.30,N,true,vec2(0.));
        // Two pale stripes and a thin one, and so on.
        float stripe=max(seam(fract(at.z*4.6)-.30,.10),max(seam(fract(at.z*4.6)-.48,.03),seam(fract(at.z*4.6)-.12,.03)));
        dye=mix(dye,vec3(.40,.35,.27),stripe);
    }else if(material==BEZEL)gloss=.045;
    vec3 base=dye*m.dye;
    // Most light is from above. A slope of the relief catches more or less.
    vec3 from=.6*(HIGH*day()+vec3(SUN.x,.35,SUN.z)*dusk()+Y*night());
    float turned=(1.+dot(m.N,from))/(1.+dot(N,from));
    vec3 lit=lighted(at,N);
    lit*=turned*turned;
    float metal=material==BRONZE?1.:0.;
    vec3 c=base*lit*ao*(1.-.75*metal);
    // The picture is a window of light. Things near it see its nearest part.
    vec2 size=vec2(p.screen.w,p.orientation.w);
    vec2 local=clamp(relative.xy/size,-1.,1.);
    vec3 delta=vec3(.6*size*local,0.)-relative;
    float reach=dot(delta,delta);
    float facing=max(0.,.2+.8*dot(m.N,delta*inversesqrt(reach)));
    vec3 spill=squared(textureLod(film,vec2(.5)+vec2(.34*local.x,.12),0.))*(p.light.y*facing*150./(60.+reach));
    c+=spill*(base+.02+.10*rim*rim)*ao*(1.-.75*day());
    // Cloth is lightest where it curves away.
    c+=nap*lit*ao*sqrt(base)*(.04+.5*rim*rim*rim);
    if(gloss>0.&&material!=BEZEL){
        vec3 r=reflect(v,m.N);
        float shine=gloss*mix(.12+.88*pow(rim,4.),1.,metal);
        // Below the sky there is the deck, in the light it has.
        vec3 seen=mix(vec3(.13,.065,.03)*lit,air(r)+.5*over(r,abs(r.y)+.1)*night(),smoothstep(-.25,.2,r.y));
        seen=mix(seen,seen*base*2.+base*WARM*lamps()*.10,metal);
        c+=shine*ao*seen;
        c+=filmed(at,r).rgb*shine*mix(vec3(.8),base,metal);
    }
    if(material==BEZEL)c+=air(reflect(v,N))*(.03+.25*pow(rim,4.));
    return c;
}
