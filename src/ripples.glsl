// Small waves on water, and the light that they gather into lines on what is
// below. scripts/water.py worked both out for a patch of it that goes on without a
// seam, over a few seconds that do too: rooms/ripples.jpg, here a layer for each
// moment. Any water can have them: what it takes is a place on it in meters
// and the time.
const float PATCH=2.4,LOOP=4.,STEEPEST=.4,BRIGHTEST=6.;
const int MOMENTS=64;
// The slope of the surface along x and z, and how much light is on what is
// some way below it, of 1 on average.
vec3 patch_of(vec2 q,float t){
    float now=fract(t/LOOP)*float(MOMENTS),one=floor(now);
    vec3 a=texture(ripples,vec3(q/PATCH,one)).rgb;
    vec3 b=texture(ripples,vec3(q/PATCH,mod(one+1.,float(MOMENTS)))).rgb;
    a=mix(a,b,now-one);
    return vec3((a.xy*2.-1.)*STEEPEST,a.z*a.z*BRIGHTEST);
}
// Two of them over each other, one turned and larger, so that nobody sees the
// same twice.
vec3 rippled(vec2 q,float t){
    vec3 a=patch_of(q,t);
#ifdef LIGHT
    return a;
#else
    const mat2 TURN=mat2(.788,.616,-.616,.788);
    vec3 b=patch_of(TURN*q*.63+.37,t*.79+1.7);
    return vec3(a.xy*.62+b.xy*TURN*.62,a.z*mix(1.,b.z,.55));
#endif
}
