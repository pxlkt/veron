// The theater screen's picture spilling softly onto the environment around
// where the screen hangs. `uv` is a panorama position; `center` and `extent`
// place the glow there. `film` is the picture, already small and soft.
vec3 screenGlow(sampler2D film,vec2 uv,vec2 center,vec2 extent,float amount){
    // The panorama wraps around behind the user.
    vec2 d=vec2(fract(uv.x-center.x+.5)-.5,uv.y-center.y)/extent;
    float spill=exp(-3.*dot(d,d))*amount;
    if(spill<=.001)return vec3(0.);
    // The swatch already integrates a broad region of the picture.
    return textureLod(film,clamp(.5+.4*d,.02,.98),0.).rgb*spill;
}
