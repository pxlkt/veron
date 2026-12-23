// Made from worlds/*.json by the tests of world/file.rs, see docs/WORLDS.md.
// What room.glsl, surface.glsl and waves.glsl ask of a world that is a file.
int own_tiles(){
    if(ROOM==3)return 3;
    return 1;
}
bool own_sky(){
    if(ROOM==3)return true;
    return false;
}
vec3 own_floor(int i){
    if(ROOM==3)return i==0?vec3(-15.0,-1.9,-16.0):i==1?vec3(15.2,0.375,-16.2):vec3(15.2,0.375,-1.8);
    return vec3(0.);
}
vec3 own_roof(int i){
    if(ROOM==3)return i==0?vec3(15.2,10.0,15.0):i==1?vec3(25.0,4.675,-1.8):vec3(25.0,4.675,8.5);
    return vec3(0.);
}
vec3 own_heart(int i){
    if(ROOM==3)return i==0?vec3(0.0,1.8,0.0):i==1?vec3(20.4,1.85,-8.6):vec3(20.4,1.85,3.5);
    return vec3(0.);
}
vec4 own_screen(int i){
    if(ROOM==3)return i==0?vec4(0.0,5.0,-15.35,7.1):i==1?vec4(24.79,2.6,-9.0,0.8):vec4(24.89,2.125,3.45,0.9);
    return vec4(0.);
}
vec4 own_turn(int i){
    if(ROOM==3)return i==0?vec4(0.0,0.0,0.0,3.994):i==1?vec4(1.570796,0.0,0.0,0.45):vec4(1.570796,0.0,0.0,0.50625);
    return vec4(0.);
}
vec4 own_amounts(vec3 times,float house){
    if(ROOM==3)return vec4(times*vec3(1.15,0.71999997,0.5),(0.5+2.7*house*house)*dot(times,vec3(0.34,0.35999998,0.4)));
    return vec4(0.);
}
vec3 own_film(){
    if(ROOM==3)return vec3(1.6,3.0,4.5);
    return vec3(0.);
}
vec4 pool_area(){
    if(ROOM==3)return vec4(-7.5,-15.0,7.5,5.0);
    return vec4(0.);
}
vec4 pool_floor(){
    if(ROOM==3)return vec4(2.0,0.125,1.9,0.36);
    return vec4(0.);
}
vec4 pool_waves(){
    if(ROOM==3)return vec4(4.0,48.0,0.0,0.0);
    return vec4(0.);
}
