// The light on the deck of Stillwater from all but the film. It changes slowly
// from one place to the next, so the browser's client has it for each vertex.

// Two bowls of fire by the bow, and the lamps along the jetty.
const vec3 FIRE=vec3(7.45,-1.3,-.6);
const vec3 WARM=vec3(1.,.46,.13);

float day(){return max(0.,1.-p.light.w);}
float dusk(){return 1.-abs(p.light.w-1.);}
float night(){return max(0.,p.light.w-1.);}
vec3 timed(vec3 a,vec3 b,vec3 c){return a*day()+b*dusk()+c*night();}
// Lamps and fires follow the house lights. By day they hardly show.
float lamps(){return (.25+1.1*p.light.x)*(1.-.8*day());}
// What burns is bright in itself, by day as well.
float burns(){return (.62+.5*p.light.x)*(1.-.3*day());}
float smoke(vec3 q){
    return mix(noise2(q.xy+q.z*1.7),noise2(q.zy+q.x*1.3+5.),.5);
}
// With the lights down the valley makes way for the picture.
float dimmed(){return mix(.62,1.15,p.light.x);}
float flicker(float side){
    float t=p.eye.w;
    return .86+.10*sin(t*7.3+side*2.)*sin(t*3.1+side)+.07*sin(t*17.+side*5.);
}
vec3 squared(vec4 c){return c.rgb*c.rgb;}

// What the sky, the fires and the strips of light under the edges give.
vec3 lighted(vec3 at,vec3 N){
    // The open sky, and the sun or the moon behind the seats.
    vec3 sky=timed(vec3(.42,.52,.66),vec3(.115,.090,.140),vec3(.0062,.0095,.0165));
    sky+=squared(textureLod(aurora,dome(normalize(N+vec3(0.,1.15,0.))),0.))*timed(vec3(0.),vec3(.06),vec3(.14))*dimmed();
    vec3 lit=sky*(.55+.45*N.y);
    lit+=timed(vec3(1.5,1.38,1.15),vec3(0.),vec3(.030,.040,.060))*max(0.,dot(N,HIGH));
    lit+=dusk()*vec3(.75,.24,.075)*max(0.,.1+dot(N,normalize(SUN+vec3(0.,.1,0.))));
    // Fires, and the strips of light under the edges.
    float glow=lamps();
    for(float side=-1.;side<2.;side+=2.){
        vec3 to=FIRE*vec3(side,1.,1.)+vec3(0.,.3,0.)-at;
        float d=dot(to,to);
        lit+=WARM*glow*flicker(side)*2.1*max(0.,.22+.78*dot(N,to*inversesqrt(d)))/(.35+d);
    }
    float ring=length(at.xz-vec2(0.,3.9));
    if(at.z<10.){
        float wall=abs(ring-5.5);
        float strip=smoothstep(3.4,6.,at.z)*exp2(-1.9*wall-1.3*abs(at.y+1.0));
        lit+=WARM*glow*(1.15*strip+.055);
        lit+=WARM*glow*.34*exp2(-7.*abs(at.y+1.04))*exp2(-3.*abs(at.z-1.83))*step(at.z,1.9);
    }else{
        float k=clamp(round((at.z-14.)/9.),0.,2.);
        vec3 to=vec3(mix(-.8,.8,mod(k,2.)),.34,14.+9.*k)-at;
        lit+=WARM*glow*1.2*max(0.,.3+.7*dot(N,normalize(to)))/(.3+dot(to,to));
    }
    return lit;
}
