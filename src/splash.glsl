// What stirs the water of a pool besides its waves: the picture that `picture` in
// world/splash.rs makes, with a pixel for each cell. Below those are its drops.
const float CELL=.125,HIGHEST=.32,GRADE=1.2;
const int DROP_ROWS=8;
vec4 known(vec4 v){return vec4((v.rgb*255.-128.)/127.,v.a);}
// How much higher the water is at `q`, its slope along x and z, and how white it is.
// It is a little steeper than it is high, as its small ripples hide much of it.
vec4 stirred(vec2 q){
    vec2 size=vec2(textureSize(splash,0));
    if(size.x<2.)return vec4(0.);
    vec2 cell=(q-pool_area().xy)/CELL;
    cell.y=min(cell.y,size.y-float(DROP_ROWS)-.5);
    return known(textureLod(splash,cell/size,0.))*vec4(HIGHEST,1.7*GRADE,1.7*GRADE,1.);
}
