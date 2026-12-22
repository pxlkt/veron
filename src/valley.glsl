// What the shaders of Stillwater agree on. The land and the sky round the
// lake are too far away to move as the viewer does, so they are pictures by
// direction, drawn once: land.comp has the mountains, heavens.comp the stars
// and the clouds. aurora.comp draws the light in the sky over and over.

// The lake below the eyes of the best seat, as LAKE in world/lake.rs.
const float LAKE=-3.2;
// Where the sun sets, and where it stands by day. The moon takes its place.
const vec3 SUN=vec3(-.9617,.0872,-.2577);
const vec3 HIGH=vec3(.6455,.6157,.4520);
// The land's picture runs all round, between two slopes.
const vec2 SLOPES=vec2(-.024,.58);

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
// The sky above, and a little below the horizon, as a disc. It keeps angles,
// so nothing is squeezed overhead and there is no seam.
const float DISC=.485;
vec2 dome(vec3 ray){
    return .5+DISC*ray.xz/(1.+max(ray.y,-.028));
}
vec3 undome(vec2 uv){
    vec2 q=(uv-.5)/DISC;
    float d=dot(q,q);
    return vec3(2.*q.x,1.-d,2.*q.y)/(1.+d);
}
// Where the land's picture has what is this far round from straight ahead,
// and at this slope.
vec2 around(vec2 way){
    return vec2(.5+way.x*.15915494,(SLOPES.y-way.y)/(SLOPES.y-SLOPES.x));
}
