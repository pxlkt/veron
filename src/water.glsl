// The surface of a pool: what it shows of the hall and of the film in it, and
// foam. What is below it is drawn as light comes through the surface by `dive` in
// surface.glsl.

// Premultiplied, as light that has been made a color.
vec4 pool(){
    vec3 V=at-p.eye.xyz;
    float far=length(V);
    V/=far;
    float tide=p.eye.w;
    float deep=at.y+pool_deep(at.z)-max(0.,at.z-pool_floor().x)*pool_floor().y;
    // There is none where the floor is above it.
    if(deep<=0.)return vec4(0.);
    vec2 slope=wave.xy;
    vec3 small=rippled(at.xz,tide);
    slope+=small.xy*smoothstep(0.,.25,deep);
    vec4 stir=stirred(at.xz);
    slope+=stir.yz;
    vec3 N=normalize(vec3(-slope.x,1.,-slope.y));
    // Seen flat, only the sides of waves that face the eye show.
    float into=max(.04,-dot(V,N));
    float shows=.02+.98*pow(1.-into,5.);
    vec3 R=reflect(V,N);
    R.y=abs(R.y);
    R=normalize(R);
    // Far off a pixel holds many waves, each of which shows something else.
    float rough=min(.30,.03+.009*far);
    vec3 seen=reflected(R,rough);
    vec4 m=mirrored(here,R,.06+rough*.5);
    seen=mix(seen,m.rgb*(1.5*p.light.y),m.a);
    int part_=part(at);
    vec3 light=around(part_,vec3(0.,1.,0.),6.)*.75+.5*around(part_,vec3(0.,-1.,0.),5.);
    light+=thrown().light*strong()*.10;
    // Who is in it is a little hidden by it. Its floor has its own water before it.
    float way=min(deep/max(.12,-V.y*.75+.2),12.);
    float murk=(1.-shows)*(1.-exp2(-way*.05));
    vec3 c=seen*shows+vec3(.03,.42,.52)*light*murk;
    float hides=shows+murk;
    // Foam where a wave breaks, and at the edge of what runs up the beach. It hangs
    // together in threads, as light does between ripples, and clear water is between
    // them: the more there is of it, the smaller are its holes.
    float foams=max(max(wave.z,.95*stir.w),max(smoothstep(.055,.008,deep),.5*smoothstep(.17,.05,deep)));
    // Less than that makes none, and most of a pool has none.
    if(foams>.08){
        vec2 q=at.xz*2.1+vec2(0.,-tide*.12);
        float threads=patch_of(q,tide*.35).z+1.5*noise2(at.xz*9.+vec2(0.,-tide*.4))-.75;
        float least=mix(2.9,.35,foams);
        float foam=smoothstep(least,least+.9,threads)*smoothstep(.08,.25,foams);
        // Thick foam is white, and what it is of is seen from nearby.
        float bubbles=noise2(at.xz*38.)+.5*noise2(at.xz*81.);
        c=mix(c,vec3(1.,1.01,1.02)*light*(1.05+.6*foam*mix(bubbles,.75,smoothstep(3.,9.,far))+.45*foams),foam*.92);
        hides=mix(hides,1.,foam*.92);
    }
    c=c/max(hides,1e-3);
    c=c/(1.+.18*max(c.r,max(c.g,c.b)));
    c=sqrt(max(c,0.))*hides;
    return vec4(c,hides)*smoothstep(0.,.02,deep);
}
