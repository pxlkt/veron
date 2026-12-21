// The penthouse palette starts after The Marquee's in world::Material.
const int DOME=14,TOWER=15,BEACON=16,TEAK=17,METAL=18,STONE=19,
          LINEN=20,JADE=21,LEAF=22,LED=23,OAK=24,SLATS=25,BEZEL=26,STREETS=27,
          CHALK=28,CLAY=29,WOOL=30,BRONZE=31,PRINT=32,MIST=33,
          PAD=34,THROW=35,CUFF=36,PILLOW=37;

float hash(vec2 cell){
    vec3 q=fract(cell.xyx*vec3(.1031,.1030,.0973));
    q+=dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}
float noise2(vec2 v){
    vec2 a=floor(v),f=fract(v);
    f=f*f*(3.-2.*f);
    return mix(mix(hash(a),hash(a+vec2(1,0)),f.x),
               mix(hash(a+vec2(0,1)),hash(a+1.),f.x),f.y);
}
vec3 timed(vec3 day,vec3 dusk,vec3 night){
    return mix(mix(day,dusk,min(1.,p.light.w)),night,max(0.,p.light.w-1.));
}
vec3 horizon(){
    return timed(vec3(.86,.93,1.),vec3(1.,.56,.35),vec3(.19,.20,.37));
}
vec3 heavens(vec3 ray){
    float h=max(ray.y,0.);
    vec3 top=timed(vec3(.105,.41,.76),vec3(.16,.17,.42),vec3(.012,.019,.066));
    vec3 sky=mix(top,horizon(),exp2(-5.*h));
    float night=max(0.,p.light.w-1.);
    float dusk=1.-abs(p.light.w-1.);
    vec3 sun=normalize(vec3(-.85,.24+.76*max(0.,1.-p.light.w),-1.));
    float d=length(ray-sun);
    sky+=vec3(1.,.52,.21)*(.47*dusk+.16)*exp2(-5.*d)*(1.-night);
    sky+=vec3(1.,.88,.53)*(1.-night)*(1.-smoothstep(.042,.046,d)+.48*exp2(-27.*d));
    if(night>0.){
        vec3 moon=normalize(vec3(.98,.51,-1.));
        float m=length(ray-moon);
        vec2 uv=ray.xz/(1.+h)*310.;
        vec2 id=floor(uv);
        float star=hash(id);
        float spot=length(fract(uv)-.22-.56*vec2(hash(id+9.),hash(id-8.)));
        float band=exp2(-28.*pow(abs(ray.x+.38*ray.z-.26*ray.y),2.));
        float nebula=noise2(ray.xz*6.)+.46*noise2(ray.xz*17.)+.18*noise2(ray.xz*53.);
        sky+=night*band*vec3(.113,.091,.19)*nebula*nebula;
        sky+=night*vec3(.72,.84,1.)*((.88-.28*noise2(ray.xy*87.))*(1.-smoothstep(.039,.043,m))+.21*exp2(-12.*m)
            +smoothstep(.967-.09*band,1.,star)*(1.-smoothstep(.015,.23,spot))*smoothstep(.06,.35,h));
    }
    // Project a cirrus layer onto a high plane, softening into the haze.
    vec2 q=ray.xz/(.19+h)*vec2(2.,4.);
    q.y+=.65*sin(q.x*.9);
    float cloud=noise2(q)*.51+noise2(q*2.3)*.28+noise2(q*5.2)*.14+noise2(q*12.)*.07;
    vec3 tint=timed(vec3(1.),mix(vec3(1.,.53,.35),vec3(.62,.39,.58),smoothstep(.12,.55,h)),vec3(.16,.19,.33));
    return mix(sky,tint,smoothstep(.42,.81,cloud)*smoothstep(.02,.19,h)*(.81-.51*night));
}
vec3 city(vec3 ray,vec3 N,float lamps){
    // A flat varying keeps the window hash stable across triangles and eyes.
    float style=seed;
    vec2 q=vec2(at.x+at.z,at.y)/vec2(1.7+1.2*style,3.1+.8*style);
    vec2 width=fwidth(q);
    float detail=1.-smoothstep(.25,.81,max(width.x,width.y));
    vec2 cell=floor(q);
    float block=mix(.5,hash(vec2(style*160.,cell.y)),detail);
    float light=hash(cell+floor(style*900.));
    vec2 pane=1.-smoothstep(vec2(.31,.24)-width*.5,vec2(.44,.39)+width*.5,abs(fract(q)-.5));
    // Ribbon windows, individual bays and full-height curtain walls.
    float bay=style<.33 ? pane.y : (style<.67 ? pane.x*pane.y : pane.x*(.58+.42*pane.y));
    float glass=mix(style<.33?.65:.48,bay,detail)*(1.-abs(N.y));
    float side=.57+.25*N.z-.18*N.x;
    vec3 wall=timed(vec3(.35,.47,.57),vec3(.27,.20,.32),vec3(.032,.047,.093))*(.46+side*style);
    vec3 reflection=timed(vec3(.25,.32,.36),vec3(.52,.24,.17),vec3(.042,.064,.12));
    wall*=mix(vec3(.58,.82,1.),vec3(1.12,.99,.78),style);
    wall+=glass*reflection*(.05+side*.48+ray.y+.21*block);
    wall+=glass*timed(vec3(.39,.44,.48),vec3(.95,.46,.23),vec3(.02))*exp2(-15.*abs(ray.y-.15+.24*style));
    float occupied=mix(.21,step(.91,light+.26*block),detail);
    wall+=glass*lamps*occupied*mix(vec3(1.,.64,.29),vec3(.50,.77,1.),step(.66,style))*(.35+.62*block);
    float fog=exp2(-length(at.xz)*.0034);
    return mix(horizon()*(.72-.23*lamps),wall,fog);
}
// Two rows of rooftops per block. Filter the kerbs and pools of
// streetlight in metres, then lose the grid in the same haze as the towers.
vec3 streets(float lamps){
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
    float parapet=exp2(-abs(inset+.7)*1.8)/(1.+aa);
    vec3 asphalt=timed(vec3(.19,.23,.28),vec3(.16,.12,.19),vec3(.022,.03,.062));
    vec3 tile=timed(vec3(.41,.49,.54),vec3(.38,.26,.29),vec3(.052,.07,.115));
    vec3 base=mix(asphalt,tile*(.49+.65*style+.54*parapet),roof*(1.-road));
    float lights=.52+.48*cos((curb.x+curb.y)*.52)*(1.-smoothstep(1.,4.,aa));
    base+=vec3(1.,.52,.16)*lamps*(.11*road+(.25+.72*lights)*exp2(-abs(d-3.)*1.2)/(1.+aa));
    float visibility=exp2(-length(at.xz)*.0034)*(1.-smoothstep(1.,6.,aa));
    return mix(horizon()*(.72-.23*lamps),base,visibility);
}
// Intersect a reflected ray with the picture in its own coordinates.
vec2 reflectionUV(){
    vec3 r=reflect(relative-localEye,normalize(localNormal));
    if(r.z>=-.001 || relative.z<=0.)return vec2(2.);
    return (relative.xy-r.xy*relative.z/r.z)/vec2(p.screen.w,p.orientation.w);
}
// The prints share a palette and a horizon, with different crops.
vec3 landscape(){
    vec2 uv=vec2(at.z-7.16,at.y-1.);
    if(at.x<3.)uv.x=-uv.x-.22;
    vec3 paper=vec3(.99,.81,.59);
    float sun=length(uv-vec2(.29,.21));
    paper=mix(vec3(.93,.32,.15),paper,smoothstep(.168,.176,sun));
    for(int i=0;i<3;i++){
        float k=float(i);
        float h=uv.y+.21*k-.37*noise2(vec2(uv.x*1.8,k*14.))+.085;
        paper=mix(vec3(.14,.49,.49)*(1.1-.34*k),paper,smoothstep(-.005,.005,h));
    }
    return paper;
}
float contact(vec2 center,vec2 halfSize){
    vec2 gap=max(abs(at.xz-center)-halfSize,0.);
    return exp2(-14.*dot(gap,gap));
}
vec3 interiorLight(vec3 N,float lamps){
    float wall=min(7.-abs(at.x),min(abs(at.x-2.),11.-at.z));
    float edge=min(wall,at.z-4.);
    float depth=at.z-4.;
    float window=exp2(-.33*depth)*(.72-.46*N.z+.23*N.y);
    vec3 light=timed(vec3(.48,.49,.53),vec3(.31,.24,.32),vec3(.105,.112,.18));
    light+=timed(vec3(.64,.76,.93),vec3(1.,.47,.24),vec3(.12,.21,.43))*window;
    float seam=abs(at.y-2.27);
    float cove=exp2(-4.*abs(edge-.31)-5.*seam);
    vec3 pendant=vec3(abs(at.x-4.5)-1.79,at.y-.39,at.z-10.16);
    float warm=.13+.22*N.y+.96*cove+1.7/(1.+4.*dot(pendant,pendant));
    float sconce=abs(abs(at.z-7.15)-1.895);
    warm+=1.36*exp2(-3.*abs(at.y-.8)-5.*sconce-3.*abs(at.x+6.72));
    warm+=.62*exp2(-6.*abs(at.y-2.37)-4.*abs(length(at.xz-vec2(-4.12,7.15))-.91));
    warm+=.97*exp2(-6.*abs(at.y-1.12)-4.*abs(at.z-10.77))*step(2.,at.x);
    warm+=.91*exp2(-5.*abs(abs(at.z-7.15)-2.16)-3.*abs(at.x+6.85));
    warm+=.87*exp2(-3.*length(vec2(at.y-.72,at.z-10.61)))*step(-.7,at.x)*step(at.x,1.8);
    light+=vec3(1.,.62,.32)*(.28+.72*lamps)*(.43+p.light.x)*max(.05,warm);
    float corner=abs(N.y)>.8 ? edge : min(abs(at.y+1.),abs(2.38-at.y));
    return light*(.67+.33*smoothstep(0.,.38,corner))*(.88+.12*N.y);
}
// Soft seams in metres. The footprint also fades fine patterns before
// they become narrower than a pixel in either eye.
float seam(float distance,float width){
    float pixel=max(.0005,fwidth(distance));
    return (1.-smoothstep(width*.5,width+pixel,abs(distance)))*min(1.,width/pixel);
}
vec3 textile(vec3 base,vec3 N,float rim){
    // A continuous three-axis weave wraps around rolls without a UV seam.
    vec3 thread=at*114.;
    float detail=1.-smoothstep(.14,.56,length(fwidth(thread)));
    vec3 yarn=cos(thread*6.28);
    float nap=noise2((at.xz+at.y*vec2(.73,-.81))*31.);
    base*=.91+.16*nap+.045*detail*dot(N*N,yarn.yzx*yarn.zxy);
    base+=.055*rim*rim;
    // Padded channels on the headboard and the backs of the sofa.
    if(material==PAD){
        vec2 p=at.x>2.?at.xy-vec2(4.5,.034):at.zy-vec2(7.15,-.36);
        vec2 size=at.x>2.?vec2(.385,1.56):vec2(.94,.836);
        vec2 edge=size*.5-abs(vec2(p.x-size.x*round(p.x/size.x),p.y));
        float d=min(edge.x,edge.y);
        float fold=exp2(-24.*max(0.,d));
        base*=1.-.59*fold-.32*seam(d-.046,.003);
        base+=vec3(.23,.18,.12)*seam(d-.039,.004);
        vec2 bias=vec2(p.x+p.y,p.x-p.y)*3.8;
        vec2 q=abs(fract(bias+.5)-.5);
        float stitch=min(q.x,q.y);
        base*=1.-.16*seam(stitch,.026)-.15*exp2(-35.*stitch);
        base+=vec3(.33,.23,.11)*seam(length(q),.048);
    }
    if(material==THROW){
        float d=abs(at.z-8.55);
        vec2 p=vec2(at.x+at.y*.6,at.z)*9.;
        float chevron=abs(fract(p.y+.7*abs(fract(p.x)-.5))-.5);
        base*=1.-.17*seam(chevron,.08);
        float trim=seam(d-.218,.012)+seam(d-.177,.004);
        base=mix(base,vec3(.92,.76,.48),trim);
    }
    if(material==CUFF){
        float d=at.z-9.55;
        float hem=abs(d)-.112;
        base*=1.-.4*seam(hem,.005);
        base=mix(base,vec3(.12,.37,.38),seam(abs(d)-.091,.009));
        base+=vec3(.27,.19,.1)*seam(abs(d)-.068,.004);
    }
    if(material==PILLOW){
        float edge=abs(at.x-4.5-.72*round((at.x-4.5)/.72));
        float d=abs(edge-.277);
        base*=1.-.36*seam(d,.004)-.26*seam(d-.013,.002);
        base*=.88+.12*smoothstep(.251,.318,edge);
    }
    return base;
}
vec3 walnut(vec2 uv){
    float curl=noise2(uv*vec2(1.3,5.));
    float grain=uv.y+.019*curl+.006*sin(uv.x*4.+uv.y*7.);
    float fiber=noise2(vec2(uv.x*2.3,grain*53.));
    float ring=grain*93.+fiber;
    float fleck=(1.-smoothstep(.12,.48,fwidth(ring)))*sin(ring*6.28);
    return mix(vec3(.305,.15,.083),vec3(.61,.394,.232),.6*curl+.4*fiber)*(.98+.074*fleck);
}
vec3 marble(vec2 uv){
    float cloud=noise2(uv*2.4);
    float drift=noise2(uv*7.+cloud);
    float line=uv.y*.82-uv.x*.53+.43*cloud+.11*drift+.028*noise2(uv*24.);
    float vein=abs(fract(line*2.)-.5);
    vec3 limestone=mix(vec3(.49,.445,.39),vec3(.91,.859,.779),.64*cloud+.36*drift);
    limestone*=1.-.27*exp2(-18.*vein)-.24*seam(vein,.009);
    return limestone+vec3(.19,.12,.04)*seam(vein-.026,.005);
}
vec3 surfaceColor(){
    vec3 V=normalize(at-p.eye.xyz),N=normalize(n);
    float lamps=smoothstep(.25,1.75,p.light.w);
    if(material==DOME)return heavens(V);
    if(material==TOWER)return city(V,N,lamps);
    if(material==BEACON)return mix(vec3(.49,.52,.59),vec3(1.,.53,.26),lamps);
    if(material==STREETS)return streets(lamps);
    bool inside=at.z>4.02;
    if(material==BEZEL){
        // Dark, coated glass on a sleeping panel.
        vec3 black=vec3(.012,.014,.021);
        if(abs(dot(at-p.screen.xyz,N))<.12)return black;
        return black+horizon()*(.035+.095*pow(max(0.,1.-abs(dot(N,V))),3.));
    }
    if(material==LED)return mix(vec3(.83,.82,.72),vec3(1.,.69,.34),lamps)*(.69+.54*p.light.x);
    vec3 base=vec3(.18,.19,.21);
    float rim=1.-abs(dot(N,V));
    float ao=finish.a;
    if(material==TEAK || material==SLATS){
        vec2 q=material==TEAK ? at.zx : vec2(at.y+at.z,at.x);
        q.y*=material==TEAK ? 5.8 : 14.;
        float board=floor(q.y);
        float line=abs(fract(q.y)-.5);
        float grain=noise2(vec2(q.x*1.6,q.y*14.+.43*sin(q.x*2.)));
        base=vec3(.68,.46,.29)*(.76+.15*hash(vec2(board,31.))+.22*grain);
        base*=1.-.52*smoothstep(.45,.49,line)*(1.-smoothstep(.08,.5,fwidth(q.y)));
        if(at.y<-.99){
            // Soft contact shadows under each chassis, table and planter.
            vec2 chair=vec2(at.x-2.35*clamp(round(at.x/2.35),-1.,1.),at.z+.68);
            vec2 gap=max(abs(chair)-vec2(.48,.92),0.);
            ao*=1.-.67*exp2(-dot(gap,gap)*15.);
            vec2 table=vec2(abs(at.x)-1.175,at.z+.47);
            ao*=1.-.91*exp2(-dot(table,table)*9.);
            float pots=min(length(vec2(abs(at.x)-5.66,at.z+4.05)),
                min(length(vec2(abs(at.x)-6.02,at.z-2.79)),length(vec2(abs(at.x)-4.95,at.z-3.09))));
            ao*=1.-.78*exp2(-4.*pots*pots);
            // Project the screen's silhouette away from the sun.
            float reach=at.z+4.8;
            float shadow=(1.-smoothstep(3.37,3.7,abs(at.x-.94*reach)))*smoothstep(0.,.24,reach)*(1.-smoothstep(3.,4.,reach));
            if(p.screen.z<4.)ao*=1.-.36*shadow*(1.-lamps);
            ao*=.62+.38*smoothstep(0.,.6,min(7.-abs(at.x),min(4.-at.z,at.z+5.)));
        }
    }
    if(material==LINEN)base=vec3(.90,.85,.76);
    if(!inside && material==LINEN && at.y<-.45){
        // A pair of woven selvedges on each chaise.
        float x=abs(at.x-2.35*round(at.x/2.35));
        float trim=abs(x-.336);
        base=mix(base,vec3(.17,.39,.41),1.-smoothstep(.014,.018,trim));
        base*=1.-.31*(1.-smoothstep(.002,.005,abs(trim-.027)));
        base*=1.-.11*exp2(-290.*pow(abs(at.z+1.24),2.));
    }
    if(material==JADE)base=vec3(.09,.49,.48);
    if(material==MIST)base=vec3(.61,.67,.66);
    if(material==PAD)base=vec3(.38,.51,.53);
    if(material==THROW)base=vec3(.075,.445,.453);
    if(material==CUFF)base=vec3(.79,.78,.7);
    if(material==PILLOW)base=vec3(.92,.87,.78);
    if(material==CHALK)base=vec3(.88,.845,.79);
    if(material==CLAY)base=vec3(.85,.36,.22);
    if(material==BRONZE)base=vec3(.76,.49,.25)+.22*rim;
    if(material==PRINT)base=landscape();
    if(material==OAK){
        vec2 uv=abs(N.y)>.5 ? at.zx : vec2(at.y,at.x+at.z);
        base=walnut(uv);
        if(at.y<-.99){
            float board=uv.y*4.;
            base*=.93+.14*hash(vec2(floor(board),13.));
            base*=1.-.27*(1.-smoothstep(.005,.018+fwidth(board),abs(fract(board)-.5)))*(1.-smoothstep(.04,.32,fwidth(board)));
        }
    }
    if(material==WOOL){
        vec2 bounds=at.x>2.?vec2(1.88,1.72)-abs(at.xz-vec2(4.5,9.06)):vec2(1.84,2.075)-abs(at.xz-vec2(-4.58,7.15));
        float d=min(bounds.x,bounds.y);
        base=mix(vec3(.21,.38,.4),vec3(.74,.67,.54),smoothstep(.08,.092,d));
        base*=1.-.5*exp2(-155.*abs(d-.135));
        vec2 lattice=vec2(at.x+at.z,at.x-at.z)*2.8;
        vec2 q=abs(fract(lattice)-.5);
        base*=1.-.23*seam(min(q.x,q.y),.036);
        base+=vec3(.14,.11,.07)*seam(length(q)-.12,.031);
    }
    if(inside && at.y<-.95 && N.y>.5){
        ao*=1.-.67*max(contact(vec2(-5.94,9.94),vec2(.23)),max(contact(vec2(1.01,5.),vec2(.23)),contact(vec2(6.,5.38),vec2(.23))));
        ao*=1.-.77*max(max(contact(vec2(4.5,9.42),vec2(1.23,1.25)),contact(vec2(-3.51,7.15),vec2(.56,1.55))),
            max(contact(vec2(-4.78,7.14),vec2(.33,.69)),contact(vec2(.38,8.21),vec2(1.,.43))));
    }
    if(inside && (material==LINEN || material==JADE || material==WOOL || material>=MIST)){
        base=textile(base,N,rim);
    }else if(material==LINEN || material==JADE){
        vec2 weave=vec2(at.x,at.y+at.z)*230.;
        base*=1.+.045*(1.-smoothstep(.14,.55,length(fwidth(weave))))*sin(weave.x*6.28)*sin(weave.y*6.28);
    }

    if(inside && material==STONE)base=marble(vec2(at.x+at.y,at.z+.6*at.y));
    else if(material==STONE)base=vec3(.61,.59,.55)*(.91+.14*noise2((at.xy+vec2(at.z*.7,at.z))*24.));
    if(material==LEAF)base=vec3(.16,.43,.24)*(.6+ao*.56);
    vec3 light=timed(vec3(.86,.94,1.),vec3(.53,.47,.61),vec3(.105,.139,.25));
    float direct=max(0.,dot(N,normalize(vec3(-.94,1.1,-1.))));
    vec3 lit=base*(light*(.61+.23*N.y)+timed(vec3(.46,.39,.26),vec3(.58,.25,.08),vec3(.02))*direct);
    float rail=min(7.-abs(at.x),at.z+5.);
    float cove=abs(at.z-3.85);
    vec3 bulb=vec3(abs(at.x)-1.175,at.y+.34,at.z+.47);
    float pool=.61*exp2(-4.*max(rail,0.)-2.*abs(at.y+.85))+.49*exp2(-cove)
        +.97/(1.+12.*dot(bulb,bulb));
    lit+=base*vec3(1.,.57,.23)*pool*lamps*(.6+p.light.x);
    if(inside)lit=base*interiorLight(N,lamps);
    if(inside && material==OAK && at.y<-.99){
        lit+=vec3(.47,.245,.094)*lamps*exp2(-5.*abs(at.x+6.32)-6.*max(abs(at.z-7.15)-1.97,0.));
    }
    if(inside && (material==BRONZE || material==CLAY)){
        float gleam=pow(max(0.,dot(reflect(V,N),normalize(vec3(.34,.87,-.4)))),18.);
        lit+=vec3(.89,.61,.37)*(.37*gleam+.11*rim*rim);
    }
    if(material==METAL)lit+=horizon()*(.08+.39*rim*rim);
    vec2 halfSize=vec2(p.screen.w,p.orientation.w);
    vec2 local=clamp(relative.xy/halfSize,-1.,1.);
    vec3 delta=vec3(.85*halfSize*local,0.)-relative;
    float falloff=1./(1.+.056*dot(delta,delta));
    float wrap=max(0.,.37+.63*dot(normalize(localNormal),normalize(delta)));
    vec2 uv=.5+vec2(.41,-.39)*local*sqrt(falloff);
    vec3 spill=textureLod(film,uv,0.).rgb*falloff*p.light.y;
    // The partition blocks spill between suites. Light from indoors
    // falls off more quickly before reaching the terrace.
    if(p.screen.z<4. && inside)spill*=exp2(-.73*(at.z-4.));
    if(p.screen.z>4.){
        spill*=step(0.,(at.x-2.)*(p.screen.x-2.))*smoothstep(-.3,.25,relative.z)/(1.+.17*dot(delta,delta));
    }
    lit+=spill*(base+.43)*(.03+1.69*lamps)*(.29+wrap);
    if(material==TEAK && at.y<-.99 && p.screen.z<4.){
        vec2 uv=reflectionUV();
        float shine=1.-smoothstep(.65,1.48,max(abs(uv.x),abs(uv.y)));
        lit+=textureLod(film,clamp(.5+uv*vec2(.5,-.5),0.,1.),0.).rgb*shine*lamps*.38*p.light.y;
    }
    return lit*ao;
}

// Shade the actual surface beyond the glass. No second pass or depth
// sorting. Only rays crossing the sliding doors pick up the reflection.
vec3 penthouse(){
    vec3 color=surfaceColor();
    if((at.z-4.)*(p.eye.z-4.)>=0.)return color;
    vec3 v=normalize(at-p.eye.xyz);
    vec3 pane=p.eye.xyz+v*((4.-p.eye.z)/v.z);
    if(abs(pane.x)>7. || pane.y< -1. || pane.y>2.44)return color;
    vec3 reflected=horizon()*.36;
    if(v.z>0. && p.screen.z<4.){
        vec2 hit=pane.xy+v.xy*((pane.z-p.screen.z)/v.z);
        vec2 uv=(hit-p.screen.xy)/vec2(p.screen.w,p.orientation.w);
        if(max(abs(uv.x),abs(uv.y))<1.)reflected=textureLod(film,.5+uv*vec2(.5,-.5),0.).rgb*p.light.y;
    }
    return mix(color,reflected,.074+.28*pow(1.-abs(v.z),3.));
}
