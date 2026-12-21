// The ambient environments, as colour along a direction. Shared by the
// panorama that glass blurs (environment.comp) and the scene drawn for each
// eye (eye.frag), so both show the same world.
//
// Sclimmer is ported from Pxl's WebGL fragment shader: two aligned scenes
// baked from sceneState("pxlkt", sunset) and sceneState("aurora", ice).
#define NS 10
const float uTime=0., uDispersion=1., uGlow=1., uBokehAmt=1., uExposure=.85, uHue=0., uGrain=.35;
const float uWave=.25, uZoom=1., uSat=1., uPalMix=1., uTaper=.55, uTwist=.3, uDepth=.6, uFade=1.;
const vec3 uBg=vec3(0.);
vec3 uC1,uC2,uC3;
const int uBandCount=7, uBokehCount=10;
const vec4 band00[7]=vec4[](
    vec4(0.423884, 0.030307, -3.054169, 0.228291),
    vec4(-0.227028, 0.259294, -0.781125, 0.340178),
    vec4(-0.081919, -0.246850, -2.669265, 0.581968),
    vec4(-1.005583, -0.788719, -0.723339, 0.297034),
    vec4(-1.079600, 0.118217, -3.012107, 0.291585),
    vec4(0.513915, -0.758811, -0.810977, 0.263000),
    vec4(-1.347902, 0.154895, -3.008097, 0.270126));
const vec4 band01[7]=vec4[](
    vec4(0.152003, 1.142885, -0.283296, 0.856298),
    vec4(0.081100, 1.222192, 0.417154, 0.866136),
    vec4(0.052470, 0.340970, 0.283858, 0.846375),
    vec4(0.089781, 0.395212, -0.458167, 1.270739),
    vec4(0.054544, 0.000000, -0.121135, 0.531729),
    vec4(0.035025, 0.000000, 0.564542, 0.954945),
    vec4(0.085398, 0.000000, 0.152737, 0.844551));
const vec4 band02[7]=vec4[](
    vec4(0.011355, 0.023886, 0.000000, 0.000000),
    vec4(0.057415, 0.028774, 0.000000, 0.000000),
    vec4(0.696624, 0.032216, 0.000000, 0.000000),
    vec4(0.872787, 0.020669, 0.000000, 0.000000),
    vec4(0.728023, 0.016387, 0.000000, 0.000000),
    vec4(0.722365, 0.032110, 0.000000, 0.000000),
    vec4(0.947183, 0.022650, 0.000000, 0.000000));
const vec4 bokeh0[10]=vec4[](
    vec4(-1.658560, -0.443807, 0.219178, 0.139312),
    vec4(0.948905, -0.306106, 0.087824, 0.157207),
    vec4(0.465168, 0.668266, 0.263863, 0.084121),
    vec4(0.009568, 0.570165, 0.062372, 0.092481),
    vec4(-1.757330, -0.430725, 0.260701, 0.000000),
    vec4(-0.757387, 0.849868, 0.309752, 0.000000),
    vec4(-0.383412, 0.639269, 0.133409, 0.000000),
    vec4(1.651477, 0.804554, 0.365052, 0.000000),
    vec4(0.916542, 0.657327, 0.075414, 0.000000),
    vec4(-0.086406, -0.624922, 0.303634, 0.000000));
const float hue0[10]=float[](0.673118, 0.706609, 0.939185, 0.962943, 0.699011, 0.376528, 0.787394, 0.322701, 0.696386, 0.044636);
const vec4 band10[7]=vec4[](
    vec4(-0.133999, 0.044926, -2.703582, -0.532414),
    vec4(0.176289, 0.050673, -2.150109, 0.283429),
    vec4(-0.916504, 0.296012, -2.708094, -0.256075),
    vec4(-0.436644, 0.119583, -1.964091, 0.268773),
    vec4(1.363037, -0.344936, -2.803812, -0.420186),
    vec4(-1.379813, 0.156866, -1.888629, 0.336782),
    vec4(1.262430, 0.726432, -3.000486, -0.320238));
const vec4 band11[7]=vec4[](
    vec4(0.083662, 1.393529, -0.525551, 0.621137),
    vec4(0.083960, 1.486327, 0.249341, 0.679369),
    vec4(0.045202, 0.397172, 0.496107, 0.570020),
    vec4(0.057547, 0.589930, 0.432915, 0.995930),
    vec4(0.077089, 0.327764, 0.118161, 1.184189),
    vec4(0.064335, 0.000000, 0.535330, 1.065151),
    vec4(0.047247, 0.000000, 0.229438, 0.753236));
const vec4 band12[7]=vec4[](
    vec4(0.079362, 0.027467, 0.000000, 0.000000),
    vec4(0.031789, 0.034817, 0.000000, 0.000000),
    vec4(0.501039, 0.021569, 0.000000, 0.000000),
    vec4(0.929539, 0.014120, 0.000000, 0.000000),
    vec4(0.396607, 0.027362, 0.000000, 0.000000),
    vec4(0.794761, 0.032666, 0.000000, 0.000000),
    vec4(0.458327, 0.022122, 0.000000, 0.000000));
const vec4 bokeh1[10]=vec4[](
    vec4(-1.185109, 0.116330, 0.201810, 0.074451),
    vec4(-1.187034, 0.081281, 0.234101, 0.044641),
    vec4(1.748524, -0.878716, 0.080567, 0.146144),
    vec4(-1.221282, -0.354117, 0.319847, 0.139380),
    vec4(1.424173, -0.888527, 0.247361, 0.080449),
    vec4(-0.027778, -0.759116, 0.076379, 0.135494),
    vec4(-1.663027, -0.670166, 0.067289, 0.127399),
    vec4(-1.056391, 0.959291, 0.217010, 0.000000),
    vec4(1.192368, 0.940914, 0.395518, 0.000000),
    vec4(-0.296411, -0.279400, 0.188814, 0.000000));
const float hue1[10]=float[](0.383143, 0.878943, 0.494356, 0.381489, 0.495882, 0.060788, 0.305976, 0.533584, 0.520843, 0.109327);
const vec4 identityA[7]=vec4[](
    vec4(90.209007, 0.400673, 2.180983, 0.532827),
    vec4(92.421269, 0.874797, 1.591377, 0.000000),
    vec4(0.040144, 1.000263, 2.446199, 0.000000),
    vec4(71.231151, 0.931252, 1.886605, 0.000000),
    vec4(16.704063, 0.592274, 2.143512, 0.952594),
    vec4(17.865854, 0.303037, 2.458082, 0.663198),
    vec4(48.605297, 0.609634, 1.702705, 0.000000));
const vec4 identityB[7]=vec4[](
    vec4(-1.476944, 1.450239, 2.935806, 0.000000),
    vec4(-1.131514, 1.428027, 2.262617, 0.000000),
    vec4(0.787784, 1.797300, 5.638106, 0.000000),
    vec4(0.516524, 1.154145, 6.005650, 0.000000),
    vec4(1.282886, 0.926137, 4.569435, 0.000000),
    vec4(-0.600017, 1.679696, 1.608252, 0.000000),
    vec4(-1.302698, 1.392448, 0.558661, 0.000000));
float hash12(vec2 p){vec3 p3=fract(vec3(p.xyx)*.1031);p3+=dot(p3,p3.yzx+33.33);return fract((p3.x+p3.y)*p3.z);}
float vnoise(vec2 p){vec2 i=floor(p),f=fract(p);vec2 u=f*f*(3.-2.*f);
  return mix(mix(hash12(i),hash12(i+vec2(1,0)),u.x),mix(hash12(i+vec2(0,1)),hash12(i+vec2(1,1)),u.x),u.y);}
float bump(float x,float c,float w){float t=(x-c)/w;return max(0.,1.-t*t);}
vec3 spectral(float x){
  return vec3(bump(x,.04,.26)+.9*bump(x,.95,.22), .12*bump(x,.38,.16)+.3*bump(x,.53,.13), 1.2*bump(x,.7,.32));}
vec3 gradient(float x){ return x<.5 ? mix(uC1,uC2,x*2.) : mix(uC2,uC3,x*2.-1.); }
vec3 hueRotate(vec3 c,float a){const vec3 k=vec3(.57735);float ca=cos(a);
  return c*ca+cross(k,c)*sin(a)+k*dot(k,c)*(1.-ca);}
vec3 gNormS; float gNormG;
vec3 pal(float x){ return mix(spectral(x)/gNormS, gradient(x)/gNormG*.72+vec3(.28/float(NS)), uPalMix); }


float square(float x){return x*x;}
vec3 sclimmer(vec2 fc,vec2 uRes,float seconds){
  float uAngle=radians(.18*seconds);
  float phase=.5-.5*cos(seconds*3.14159265/55.);

  uC1=mix(vec3(1.000000, 0.259027, 0.042987),vec3(0.042987, 0.751895, 1.000000),phase);
  uC2=mix(vec3(1.000000, 0.023104, 0.157281),vec3(0.065754, 0.103634, 1.000000),phase);
  uC3=mix(vec3(0.201096, 0.020951, 1.000000),vec3(0.535642, 0.020951, 1.000000),phase);
  vec2 p=(fc-.5*uRes)/(.5*min(uRes.x,uRes.y));
  if(uRes.y>uRes.x) p=vec2(p.y,-p.x);
  float ca=cos(uAngle), sa=sin(uAngle);
  p=mat2(ca,sa,-sa,ca)*p/uZoom;
  float t=uTime;
  gNormS=vec3(0.); vec3 gs=vec3(0.);
  for(int k=0;k<NS;k++){ float l=float(k)/float(NS-1); gNormS+=spectral(l); gs+=gradient(l); }
  gNormG=max(dot(gs,vec3(.2126,.7152,.0722)),.001);
  vec3 col=vec3(.004,.01,.06)*(1.-smoothstep(0.,2.4,length(p-vec2(.4,-.3))))*min(uGlow,1.5);
  for(int i=0;i<10;i++){ if(i>=uBokehCount) break;
    vec4 b=mix(bokeh0[i],bokeh1[i],phase); float d=length(p-b.xy)/b.z;
    vec3 c=pal(mix(hue0[i],hue1[i],phase))*float(NS)*.8+.15;
    col+=c*b.w*uBokehAmt*exp(-d*d*1.5);
  }
  for(int i=0;i<7;i++){ if(i>=uBandCount) break;
    vec4 geom=mix(band00[i],band10[i],phase);
    vec4 light=mix(band01[i],band11[i],phase);
    vec2 haze=mix(band02[i],band12[i],phase).xy;
    vec4 a=identityA[i], b=identityB[i];
    float signK=geom.w<0.?-1.:1., radius=1./max(abs(geom.w),.008);
    vec2 normal=vec2(-sin(geom.z),cos(geom.z))*signK;
    vec4 A=vec4(geom.xy+normal*radius,radius,max(light.x,.005));
    vec4 B=vec4(light.yzw,a.x);
    vec4 C=vec4(haze.y,a.y,signK,a.z);
    vec4 D=vec4(-normal,a.w,b.x);
    vec4 E=vec4(b.yz,haze.x,1e4);
    vec2 q=p-A.xy; float r=length(q);
    float th=atan(D.x*q.y-D.y*q.x, dot(D.xy,q));
    float sg=C.z; float s=th*A.z*sg; float sd=B.w;
    float warp=C.x*uWave*((vnoise(vec2(s*C.y+sd,sd))-.5)*2.+.4*sin(s*C.y*1.7+sd*6.+t*.3*D.w));
    float d=(r-A.z)*sg+warp;
    float w=A.w*(.75+.5*vnoise(vec2(s*.5+sd*3.,1.7+t*.04)));
    float env=exp(-square((s-B.y)/(B.z*1.5)));
    w*=mix(1.,.06+.94*env,uTaper);
    float z=E.z*uDepth;
    w*=1.+z*1.4;
    float tw=abs(cos(s*E.x+E.y+t*.15*D.w));
    w*=mix(1.,.14+.86*tw,uTwist);
    float along=mix(.12,1.,exp(-square((s-B.y)/B.z)))*(.35+.9*vnoise(vec2(s*.6+sd*5.+t*.04,4.2)));
    along*=1.-smoothstep(1.1,2.6,abs(th));
    along*=mix(1.,1.+.8*(1.-tw),uTwist)*(1.-z*.55);
    float f=E.w;
    along*=(1.-smoothstep(f-.5,f+.3,s))*(1.+2.2*exp(-square((s-f+.35)/.45)));
    float amp=B.x*along;
    if(amp<.002) continue;
    vec3 bc=vec3(0.);
    for(int k=0;k<NS;k++){
      float l=float(k)/float(NS-1);
      float dd=d+(l-.5)*w*C.w*uDispersion;
      float prof=exp(-dd*dd/(w*w));
      float dd2=dd-w*1.7*D.z; prof+=.6*D.z*exp(-dd2*dd2/(w*w*.35));
      bc+=pal(l)*prof;
    }
    col+=bc*amp*1.5;
    vec3 tint=mix(pal(.7),pal(.9),fract(sd*.37))*float(NS)*.7+vec3(.03,.05,.15);
    col+=tint*amp*uGlow*.12*exp(-abs(d)/(w*4.));
  }
  col=max(hueRotate(col,uHue),0.);
  col=1.-exp(-col*uExposure*uFade);
  float lum=dot(col,vec3(.299,.587,.114)); col=max(mix(vec3(lum),col,1.4*uSat),0.);
  col=pow(col,vec3(1.05));
  vec2 v=fc/uRes-.5; col*=1.-.35*dot(v,v)*2.;
  col=1.-(1.-clamp(col,0.,1.))*(1.-uBg);
  col+=(hash12(fc+fract(t*7.13)*517.)-.5)*uGrain*.07*uFade;

  return clamp(col,0.,1.);
}

const float PI=3.14159265;
const float TAU=6.2831853;

// All landmarks live in standing space. Use periodic azimuth cells for
// distant points and unit directions for surfaces crossing the poles.
float noise3(vec3 p){
    vec3 cell=floor(p), f=fract(p);
    f=f*f*(3.-2.*f);
    vec2 q=cell.xy+cell.z*vec2(37,113);
    return mix(vnoise(q+fract(p.xy)),vnoise(q+vec2(37,113)+fract(p.xy)),f.z);
}
float mist(vec3 p){
    return .52*noise3(p)+.28*noise3(p*2.13)+.14*noise3(p*4.37)+.06*noise3(p*9.1);
}
float stars(vec3 d,float density){
    vec3 q=d*density, cell=floor(q);
    vec2 id=cell.xy+cell.z*vec2(11,29);
    float h=hash12(id);
    vec3 offset=vec3(hash12(id+13.),hash12(id+31.),hash12(id+57.));
    float r=length(fract(q)-(.25+.5*offset));
    return smoothstep(.87,1.,h)*exp(-110.*r*r);
}
vec3 horizon(vec3 d){
    return normalize(vec3(d.x,.00001,d.z));
}
// Per-cell luminous bells. The canopy contracts while the filaments
// trail the previous stroke. Small, distant colonies drift more slowly.
vec3 shoal(float az,float el,float t,float count,float seed){
    float lane=az/TAU*count, cell=floor(lane);
    float h=hash12(vec2(mod(cell,count),seed));
    float a=t*(.24+h*.13)+61.*h;
    float size=(.055+.064*h)*12./count;
    float x=(fract(lane)-.5)*TAU/count;
    float y=el-(.12+.82*hash12(vec2(h,seed))+.044*sin(a));
    vec2 p=vec2(x*cos(el),y)/size;
    p.x+=.09*sin(2.*p.y+a);
    float pulse=sin(a*2.);
    p.x*=1.+.12*pulse;
    float r=length(vec2(p.x,p.y*1.45));
    float rim=exp(-22.*abs(r-.82));
    float bell=(.46*rim+.32*exp(-r*r*1.8)+.15*exp(-12.*abs(p.y)))
        *smoothstep(-.08,.04,p.y+.044*cos(16.*p.x))*(1.-smoothstep(.8,.92,r));
    float tendril=sin(13.*p.x+1.7*sin(3.*p.y-a)+sin(p.y*5.+a));
    float tails=exp(-8.*abs(tendril))*exp(-1.65*abs(p.y)-2.7*p.x*p.x)
         *smoothstep(0.,.12,-p.y);
    float glow=exp(-1.8*r)*.22;
    return mix(vec3(.05,.88,.92),vec3(.72,.38,1.),h)
        *(bell+glow+tails*.85)*(1.-smoothstep(.34,.49,abs(fract(lane)-.5)))
        *(1.-smoothstep(1.18,1.5,abs(el)))*min(1.,14./count);
}
vec3 undertow(vec3 d,float az,float el,float t){
    vec3 c=vec3(.004,.024,.061);
    // Ripples on a water surface overhead, with shafts falling into the trench.
    vec2 q=d.xz/max(.08,d.y+.14);
    float light=mist(vec3(q*2.,t*.046));
    float net=abs(light-.51);
    float surface=(.17+light*.42+.24*exp(-48.*net))*smoothstep(.08,1.,d.y);
    float shafts=noise3(horizon(d)*11.+vec3(0,t*.05,0));
    c+=vec3(.015,.48,.62)*(surface+.24*shafts*shafts*smoothstep(-.38,.84,d.y));
    c+=shoal(az,el,t,12.,8.)+shoal(az+.32,el,t*.7,23.,33.);
    // Layered, bioluminescent topography below the observer.
    vec3 dir=horizon(d);
    for(int i=0;i<5;i++){
        float k=float(i);
        float ridge=-.26-k*.135+.25*(mist(dir*(3.+k)+k*7.)-.5);
        float dist=d.y-ridge;
        c=mix(c,vec3(.004,.033,.062)*(.95-k*.12),1.-smoothstep(-.007,.002,dist));
        c+=vec3(.01,.37,.4)*exp(-95.*abs(dist))*(.2+.65*noise3(dir*23.+t*.04+k));
    }
    return c+vec3(.2,.86,.9)*stars(d+vec3(0,-t*.0007,0),42.)*.36;
}
// A dark companion planet, with an inclined ring plane that passes
// behind its northern limb and in front of the southern one.
vec3 orrery(vec3 d,float t){
    vec3 axis=normalize(vec3(.68,.43,-.82));
    vec3 east=normalize(cross(axis,vec3(0,1,0)));
    vec3 north=cross(east,axis);
    vec3 c=vec3(.015,.008,.037);
    float dust=mist(d*4.+vec3(.012*t,0,0));
    float belt=dot(d,normalize(vec3(-.45,.8,.32)));
    c+=mix(vec3(.14,.025,.16),vec3(.036,.098,.25),dust)*exp(-6.*abs(belt))*(.18+dust);
    c+=vec3(.86,.69,.59)*(stars(d,94.)*.48+stars(d,42.)*.62);
    float f=dot(d,axis);
    if(f<=.05)return c;
    vec2 uv=vec2(dot(d,east),dot(d,north))/f;
    float r=length(uv), edge=abs(r-.39);
    float sun=exp(-4.*length(uv-vec2(-.28,.26)));
    c+=vec3(1.,.39,.11)*(.2+sun)*(.45*exp(-13.*edge)+.76*exp(-170.*edge));
    vec2 ring=mat2(.94,-.342,.342,.94)*uv;
    vec2 disk=ring*vec2(1.,4.8);
    float radius=length(disk);
    float bands=smoothstep(.47,.49,radius)*(1.-smoothstep(.83,.89,radius));
    bands*=.45+.5*vnoise(vec2(radius*89.,.6))+.05*sin(460.*radius);
    bands*=.15+.85*smoothstep(.006,.018,abs(radius-.66));
    float shadow=smoothstep(-.37,.22,-ring.x+abs(ring.y)*2.);
    vec3 rings=vec3(1.,.63,.38)*bands*(.1+.56*shadow);
    // A pinpoint moon traverses the rings on a slow 4-minute orbit.
    vec2 moon=vec2(cos(t*.026),sin(t*.026))*.72;
    rings+=vec3(1.,.89,.65)*exp(-78.*length((disk-moon)*vec2(1.,.3)));
    vec3 planet=vec3(.013,.009,.032)+vec3(.33,.098,.045)*sun*
        (.19+noise3(vec3(uv.x*4.+t*.013,ring.y*48.,1.))*.23+exp(-33.*edge));
    c=mix(planet,c,smoothstep(.383,.39,r));
    return c+rings*max(smoothstep(.387,.394,r),1.-step(0.,ring.y));
}
// A paper lantern festival on a mountain lake. The inverted sky breaks
// into horizontal streaks on the water, giving the room a stable horizon.
vec3 lanterns(vec3 d,float az,float el,float t){
    float y=el+.16;
    bool lake=y<0.;
    float ripple=vnoise(vec2(9.*sin(az),y*146.+t*.36))-.5;
    if(lake){
        az+=.055*ripple;
        y=-y*(.92+.15*ripple);
    }
    vec3 dir=vec3(sin(az),0,-cos(az));
    vec3 c=mix(vec3(.29,.067,.076),vec3(.025,.009,.072),smoothstep(.0,.83,y));
    c+=vec3(.19,.038,.091)*mist(d*4.+t*.008);
    for(int i=0;i<4;i++){
        float k=float(i);
        float ridge=(.57-.118*k)*mist(dir*(3.+k)+k*11.);
        c=mix(vec3(.049,.022,.071)*(1.3-.26*k),c,smoothstep(ridge-.002,ridge+.002,y));
    }
    for(int i=0;i<6;i++){
        float k=float(i),count=18.+k*9.;
        float lane=az*count/TAU+.33*k;
        float seed=hash12(vec2(mod(floor(lane),count),k));
        float speed=.005+.008*seed;
        float h=fract(seed*26.+t*speed);
        float height=.04+h*1.33;
        float size=(.014+.022*seed)/(1.+k*.46);
        vec2 p=vec2((fract(lane)-.5)*TAU/count+.009*sin(6.*h+k),y-height)/size;
        p.x*=max(.48,cos(height));
        float fade=smoothstep(.0,.15,h)*(1.-smoothstep(.76,1.,h));
        vec2 box=abs(p)-vec2(.43,.65);
        float edge=length(max(box,0.))-.12;
        float wick=exp(-3.*length(p+vec2(0.,.42)));
        vec3 paper=mix(vec3(.97,.13,.037),vec3(1.,.69,.23),seed);
        vec3 light=paper*((1.-smoothstep(-.07,.13,edge))*.64+.39*exp(-.75*length(p)))+vec3(1.,.79,.41)*wick;
        c+=light*fade*(1.-smoothstep(.34,.5,abs(fract(lane)-.5)));
    }
    if(lake)c*=vec3(.58,.51,.72)*(.76+.55*ripple)*smoothstep(-1.5,-.02,el);
    return mix(c,vec3(.017,.01,.044),smoothstep(1.3,1.57,abs(el)));
}
// Colour of environment `scene` along `d`, a unit direction in the desktop's
// own frame: -Z ahead, +Y up. Scene numbers follow `Environment`.
vec3 environment(uint scene,vec3 d,float seconds){
    // Black, and the real world, which iris.frag draws.
    if(scene>=4u)return vec3(0.);
    float az=atan(d.x,-d.z), el=asin(clamp(d.y,-1.,1.));
    if(scene==0u){
        // The flat picture wraps the front of the sphere and fades out
        // towards the back and the poles.
        vec2 p=vec2(az,el)*(3./PI);
        vec3 c=sclimmer((p+vec2(2.,1.))*512.,vec2(2048.,1024.),seconds);
        vec2 fade=smoothstep(vec2(2.1,1.),vec2(3.,1.5),abs(p));
        return mix(c,vec3(.006,.006,.023),max(fade.x,fade.y));
    }
    vec3 c;
    if(scene==1u)c=undertow(d,az,el,seconds);
    else if(scene==2u)c=orrery(d,seconds);
    else c=lanterns(d,az,el,seconds);
    // Reduce contrast in the work area without moving with the headset.
    return c*mix(.43,.93,smoothstep(.25,.95,length(vec2(az,el*1.35))));
}
