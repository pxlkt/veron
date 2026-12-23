// What of a room's light goes by the time of day and the film alone, so that it is
// worked out at the corners and not in every pixel.

// Of day, dusk and night, the one or two there are.
vec3 timed(vec3 a,vec3 b,vec3 c){
    return p.light.w<1.?mix(a,b,p.light.w):mix(b,c,p.light.w-1.);
}
// How used the eyes are to the light inside. They take a few steps to be.
float used(){return ROOM!=PENTHOUSE?0.:smoothstep(2.6,5.2,p.eye.z);}
// How strongly the film lights the room, against the lamps and the day: outside and
// inside. Then how much brighter one side of the glass is than the other, as a power
// of 2, and as much of that as the eyes are used to.
vec4 rated(){
    vec2 film=vec2(3.2),glass=vec2(0.);
    if(ROOM>CABIN){vec3 much=own_film();film=vec2(timed(much.xxx,much.yyy,much.zzz).x);}
    // As it falls on the deck.
    if(ROOM==CABIN)film=vec2(2.-1.5*max(0.,1.-p.light.w));
    if(ROOM==PENTHOUSE){
        film=vec2(timed(vec3(.4),vec3(1.4),vec3(1.6)).x,timed(vec3(1.8),vec3(2.6),vec3(2.6)).x);
        glass.x=.3*log2(timed(vec3(13.7),vec3(3.75),vec3(1.6)).x);
        glass.y=glass.x*used();
    }
    return vec4(film*p.light.y,glass);
}
