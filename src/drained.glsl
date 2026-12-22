// What is left of a color once so much of it has drained away: gray, with the
// shadows darker and what is bright as bright as it was.
vec3 drained(vec3 c,float much){
    float gray=dot(c,vec3(.299,.587,.114));
    return mix(c,vec3(gray*mix(.7,1.,gray)),much);
}
