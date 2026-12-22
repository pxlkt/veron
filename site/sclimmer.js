/*!
 * Sclimmer — iridescent light-streak generator (WebGL, no dependencies)
 *
 * Usage A (auto-embed):
 *   <div data-sclimmer="your-name" style="height:400px"></div>
 *   <script src="sclimmer.js"></script>
 *
 *   Optional attributes:
 *     data-animate                     animate the light
 *     data-motion                      fade in from black, drift, and morph between scenes
 *     data-settings='{"hue":20}'       override any setting (see DEFAULTS)
 *
 * Usage B (script):
 *   const s = new Sclimmer(canvas, { seed: "your-name", animate: true });
 *   s.set({ dispersion: 1.4, palette: 1, color1: "#ff8a3d" });
 *   const blob = await s.toBlob(3840, 2160);
 */
(function (global) {
  'use strict';

  var MAX_BANDS = 7, MAX_BOKEH = 10;

  var DEFAULTS = {
    // shape
    style: 'auto',   // 'auto' (seed decides) | 'flow' | 'cross' | 'fan' | 'orbit'
    spread: 0.6,     // how far bands diverge from each other; 0 = parallel
    density: 1,      // how many light bands (multiplier)
    bend: 1,         // arc curvature multiplier; 0 = straight lines
    wave: 0.25,      // wobble along the bands (kept low: smooth arcs, no ripples)
    thickness: 1,    // band width multiplier
    taper: 0.55,     // bands thin out towards their ends
    twist: 0.3,      // ribbon twist: width pinches and flares along the band
    depth: 0.6,      // far bands get softer, wider and dimmer
    angle: 0,        // degrees, rotates the whole composition
    zoom: 1,
    // light
    dispersion: 1,   // rainbow separation at band edges
    glow: 1,         // soft haze around bands
    bokeh: 1,        // out-of-focus background blobs
    exposure: 1.25,
    // color
    palette: 1,      // 0 = natural spectrum, 1 = color1 → color2 → color3
    color1: '#ff8a3d',
    color2: '#ff2e6e',
    color3: '#7b2cff',
    hue: 0,          // degrees, added to the seed's own tint
    saturation: 1,
    background: '#000000',
    // finish
    grain: 0.35,
    speed: 1,        // animation speed
    time: 0          // frozen moment for still images
  };

  /* ---------- seeded randomness ---------- */

  function hashString(str) {
    var h1 = 0xdeadbeef, h2 = 0x41c6ce57;
    for (var i = 0; i < str.length; i++) {
      var ch = str.charCodeAt(i);
      h1 = Math.imul(h1 ^ ch, 2654435761);
      h2 = Math.imul(h2 ^ ch, 1597334677);
    }
    h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507) ^ Math.imul(h2 ^ (h2 >>> 13), 3266489909);
    h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507) ^ Math.imul(h1 ^ (h1 >>> 13), 3266489909);
    return (h1 ^ h2) >>> 0;
  }

  function mulberry32(a) {
    return function () {
      a |= 0; a = (a + 0x6D2B79F5) | 0;
      var t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }

  function hexToRgb(hex, linear) {
    var m = /^#?([0-9a-f]{6})$/i.exec(String(hex).trim());
    var n = m ? parseInt(m[1], 16) : 0;
    var c = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map(function (v) { return v / 255; });
    return linear ? c.map(function (v) { return Math.pow(v, 2.2); }) : c;
  }

  /* ---------- composition from a seed ---------- */
  // Coordinates: y in [-1, 1], x in about [-1.78, 1.78] (16:9 reference).
  // Each band is an arc through an anchor point. The seed only rolls random
  // numbers; layout() turns them into geometry for the chosen style, spread
  // and bend, so those settings can change without reseeding.

  var STYLES = ['flow', 'cross', 'fan', 'orbit'];
  var BASE_BANDS = { flow: [3, 5], cross: [4, 6], fan: [5, 7], orbit: [4, 7] };
  // fan: hero bands sit in the middle of the fan, the rest alternate outwards
  var FAN_ORDER = [0, 0.5, -0.5, 1, -1, 1.5, -1.5];

  function generate(seed) {
    var rnd = mulberry32(hashString(String(seed).trim().toLowerCase()));
    var R = function (a, b) { return a + (b - a) * rnd(); };

    var sr = rnd();
    var g = {
      style: sr < 0.3 ? 'flow' : sr < 0.55 ? 'cross' : sr < 0.8 ? 'fan' : 'orbit',
      flow: R(-0.7, 0.7),
      side: rnd() < 0.5 ? -1 : 1,
      cross: R(0.7, 1.3) * (rnd() < 0.5 ? -1 : 1),
      flip: rnd() < 0.5,
      fx: R(0.7, 1.5), fy: R(-0.6, 0.6),                  // fan focal point (mirrored by flip)
      // orbit center sits off a corner so the rings sweep diagonally across the frame
      ox: R(1.3, 2.3) * (rnd() < 0.5 ? -1 : 1), oy: R(0.9, 1.8) * (rnd() < 0.5 ? -1 : 1), or: R(0.9, 1.6),
      countRoll: rnd()
    };

    var bands = [];
    for (var i = 0; i < MAX_BANDS; i++) {
      var hero = i < 2;
      var r = [];
      for (var j = 0; j < 6; j++) r.push(rnd());
      bands.push({
        r: r,
        width: hero ? R(0.07, 0.16) : R(0.02, 0.09),
        intensity: hero ? R(1.0, 1.5) : R(0.25, 0.7),
        hotspot: R(-0.6, 0.6), hotspotWidth: R(0.5, 1.4),
        seed: rnd() * 100,
        warpAmp: R(0.01, 0.035), warpFreq: R(0.3, 1.1),
        disp: R(1.4, 2.6), _retired: rnd(),  // keeps the random sequence, so seeds keep their shapes
        split: rnd() < 0.45 ? R(0.3, 1) : 0,
        speed: R(0.5, 1.5) * (rnd() < 0.5 ? -1 : 1),
        twistFreq: R(0.8, 2.6), twistPhase: R(0, 6.283),
        depth: hero ? R(0, 0.15) : R(0.2, 1)
      });
    }

    var bokeh = [];
    for (var k = 0; k < MAX_BOKEH; k++) {
      bokeh.push({
        x: R(-1.8, 1.8), y: R(-1, 1), radius: R(0.06, 0.4),
        intensity: R(0.03, 0.16), hue: rnd()
      });
    }

    return {
      seed: String(seed),
      style: g.style, g: g,
      bokehCount: 4 + Math.floor(rnd() * 6),
      tint: R(-25, 25),
      bands: bands, bokeh: bokeh
    };
  }

  function lerp(a, b, t) { return a + (b - a) * t; }

  // Resolve every band into circle center / radius / anchor direction.
  function layout(P, S) {
    var style = STYLES.indexOf(S.style) >= 0 ? S.style : P.style;
    var g = P.g, sp = S.spread, bend = Math.max(S.bend, 0.03);
    var span = BASE_BANDS[style];

    var shaped = P.bands.map(function (b, i) {
      var r = b.r, hero = i < 2;
      var u = function (k) { return r[k] * 2 - 1; };
      var ax, ay, nx, ny, radius, ang, side;

      if (style === 'orbit') {
        // nested arcs around a shared, mostly off-screen center
        var cx = g.ox + u(0) * 0.5 * sp, cy = g.oy + u(1) * 0.5 * sp;
        radius = g.or + i * lerp(0.2, 0.4, r[4]) * (0.6 + sp);
        var phi = Math.atan2(-cy, -cx) + u(2) * (0.15 + 0.6 * sp);
        nx = -Math.cos(phi); ny = -Math.sin(phi);
        ax = cx + Math.cos(phi) * radius; ay = cy + Math.sin(phi) * radius;
      } else {
        if (style === 'flow') {
          ax = u(0) * (hero ? 0.7 : 1.6); ay = u(1) * (hero ? 0.4 : 0.95);
          ang = g.flow + u(2) * (hero ? 0.3 : 0.75) * (0.1 + 1.6 * sp);
          side = r[3] < 0.8 ? g.side : -g.side;
          radius = hero ? lerp(1.5, 4.2, r[4]) : lerp(1.0, 5.0, r[4]);
        } else if (style === 'cross') {
          // two families of bands meeting at an angle
          var fam = i % 2;
          ax = u(0) * (hero ? 0.5 : 1.4); ay = u(1) * (hero ? 0.35 : 0.9);
          ang = g.flow + fam * g.cross * (0.4 + sp) + u(2) * 0.35 * sp;
          side = (fam ? -g.side : g.side) * (r[3] < 0.85 ? 1 : -1);
          radius = lerp(1.6, 5.0, r[4]);
        } else { // fan: bands radiate from one focal point
          var dir = g.flip ? -1 : 1;
          var fx = -g.fx * dir, fy = g.fy;
          var base = Math.atan2(-fy, -fx);
          var theta = base + FAN_ORDER[i] * (0.08 + 0.55 * sp) + u(2) * 0.04;
          var dist = lerp(0.5, 1.3, r[0]);
          ax = fx + Math.cos(theta) * dist; ay = fy + Math.sin(theta) * dist;
          ang = theta;
          side = g.side;
          radius = lerp(2.0, 5.0, r[4]);
        }
        nx = -Math.sin(ang) * side; ny = Math.cos(ang) * side;
      }

      radius /= bend;
      return {
        cx: ax + nx * radius, cy: ay + ny * radius, radius: radius,
        adx: -nx, ady: -ny,
        ax: ax, ay: ay, nx: nx, ny: ny,
        widthScale: style === 'orbit' ? 0.7 : 1  // nested rings read better a little thinner
      };
    });

    var count = span[0] + Math.floor(g.countRoll * (span[1] - span[0] + 1));
    return { bands: shaped, count: Math.max(1, Math.min(MAX_BANDS, Math.round(count * S.density))) };
  }

  /* ---------- shaders ---------- */

  var VERT = 'attribute vec2 aPos;void main(){gl_Position=vec4(aPos,0.,1.);}';

  var FRAG = [
    'precision highp float;',
    '#define NS 10',
    'uniform vec2 uRes; uniform float uTime;',
    'uniform int uBandCount; uniform vec4 uBandA[7]; uniform vec4 uBandB[7]; uniform vec4 uBandC[7]; uniform vec4 uBandD[7]; uniform vec4 uBandE[7];',
    'uniform int uBokehCount; uniform vec4 uBokehA[10]; uniform float uBokehHue[10];',
    'uniform float uDispersion, uGlow, uBokehAmt, uExposure, uHue, uGrain;',
    'uniform float uWave, uAngle, uZoom, uSat, uPalMix, uTaper, uTwist, uDepth, uFade;',
    'uniform vec3 uC1, uC2, uC3, uBg;',

    'float hash12(vec2 p){vec3 p3=fract(vec3(p.xyx)*.1031);p3+=dot(p3,p3.yzx+33.33);return fract((p3.x+p3.y)*p3.z);}',
    'float vnoise(vec2 p){vec2 i=floor(p),f=fract(p);vec2 u=f*f*(3.-2.*f);',
    '  return mix(mix(hash12(i),hash12(i+vec2(1,0)),u.x),mix(hash12(i+vec2(0,1)),hash12(i+vec2(1,1)),u.x),u.y);}',

    // 0 = red ... 1 = violet. Green is held back so mixes lean magenta / cyan / blue.
    'float bump(float x,float c,float w){float t=(x-c)/w;return max(0.,1.-t*t);}',
    'vec3 spectral(float x){',
    '  return vec3(bump(x,.04,.26)+.9*bump(x,.95,.22), .12*bump(x,.38,.16)+.3*bump(x,.53,.13), 1.2*bump(x,.7,.32));}',
    'vec3 gradient(float x){ return x<.5 ? mix(uC1,uC2,x*2.) : mix(uC2,uC3,x*2.-1.); }',

    'vec3 hueRotate(vec3 c,float a){const vec3 k=vec3(.57735);float ca=cos(a);',
    '  return c*ca+cross(k,c)*sin(a)+k*dot(k,c)*(1.-ca);}',

    'vec3 gNormS; float gNormG;',
    // palette sample, normalised so that summing all NS samples gives ~unit brightness
    // custom colours keep some white so overlapping bands still burn to a hot core
    'vec3 pal(float x){ return mix(spectral(x)/gNormS, gradient(x)/gNormG*.72+vec3(.28/float(NS)), uPalMix); }',

    'void main(){',
    '  vec2 fc=gl_FragCoord.xy;',
    '  vec2 p=(fc-.5*uRes)/(.5*min(uRes.x,uRes.y));',
    '  if(uRes.y>uRes.x) p=vec2(p.y,-p.x);',
    '  float ca=cos(uAngle), sa=sin(uAngle);',
    '  p=mat2(ca,sa,-sa,ca)*p/uZoom;',
    '  float t=uTime;',
    '  gNormS=vec3(0.); vec3 gs=vec3(0.);',
    '  for(int k=0;k<NS;k++){ float l=float(k)/float(NS-1); gNormS+=spectral(l); gs+=gradient(l); }',
    '  gNormG=max(dot(gs,vec3(.2126,.7152,.0722)),.001);',

    // deep blue ambient
    '  vec3 col=vec3(.004,.01,.06)*smoothstep(2.4,0.,length(p-vec2(.4,-.3)))*min(uGlow,1.5);',

    // bokeh
    '  for(int i=0;i<10;i++){ if(i>=uBokehCount) break;',
    '    vec4 b=uBokehA[i]; float d=length(p-b.xy)/b.z;',
    '    vec3 c=pal(uBokehHue[i])*float(NS)*.8+.15;',
    '    col+=c*b.w*uBokehAmt*exp(-d*d*1.5);',
    '  }',

    // light bands
    '  for(int i=0;i<7;i++){ if(i>=uBandCount) break;',
    '    vec4 A=uBandA[i]; vec4 B=uBandB[i]; vec4 C=uBandC[i]; vec4 D=uBandD[i]; vec4 E=uBandE[i];',
    '    vec2 q=p-A.xy; float r=length(q);',
    '    float th=atan(D.x*q.y-D.y*q.x, dot(D.xy,q));',
    // C.z: curvature sign. Keeps "along" and "across" oriented the same way when
    // the arc's center swaps sides, so a band can morph through a straight line.
    '    float sg=C.z; float s=th*A.z*sg; float sd=B.w;',
    '    float warp=C.x*uWave*((vnoise(vec2(s*C.y+sd,sd))-.5)*2.+.4*sin(s*C.y*1.7+sd*6.+t*.3*D.w));',
    '    float d=(r-A.z)*sg+warp;',
    '    float w=A.w*(.75+.5*vnoise(vec2(s*.5+sd*3.,1.7+t*.04)));',
    // taper: thin towards the ends, like a swoosh
    '    float env=exp(-pow((s-B.y)/(B.z*1.5),2.));',
    '    w*=mix(1.,.06+.94*env,uTaper);',
    // depth: far bands are wider, softer, dimmer
    '    float z=E.z*uDepth;',
    '    w*=1.+z*1.4;',
    // ribbon twist: width pinches where the ribbon turns edge-on, which also brightens it
    '    float tw=abs(cos(s*E.x+E.y+t*.15*D.w));',
    '    w*=mix(1.,.14+.86*tw,uTwist);',
    '    float along=mix(.12,1.,exp(-pow((s-B.y)/B.z,2.)))*(.35+.9*vnoise(vec2(s*.6+sd*5.+t*.04,4.2)));',
    '    along*=smoothstep(2.6,1.1,abs(th));',
    '    along*=mix(1.,1.+.8*(1.-tw),uTwist)*(1.-z*.55);',
    // E.w: reveal front along the band; light is drawn in behind a bright leading head
    '    float f=E.w;',
    '    along*=(1.-smoothstep(f-.5,f+.3,s))*(1.+2.2*exp(-pow((s-f+.35)/.45,2.)));',
    '    float amp=B.x*along;',
    '    if(amp<.002) continue;',
    '    vec3 bc=vec3(0.);',
    '    for(int k=0;k<NS;k++){',
    '      float l=float(k)/float(NS-1);',
    '      float dd=d+(l-.5)*w*C.w*uDispersion;',
    '      float prof=exp(-dd*dd/(w*w));',
    '      float dd2=dd-w*1.7*D.z; prof+=.6*D.z*exp(-dd2*dd2/(w*w*.35));',
    '      bc+=pal(l)*prof;',
    '    }',
    '    col+=bc*amp*1.5;',
    '    vec3 tint=mix(pal(.7),pal(.9),fract(sd*.37))*float(NS)*.7+vec3(.03,.05,.15);',
    '    col+=tint*amp*uGlow*.12*exp(-abs(d)/(w*4.));',
    '  }',

    '  col=max(hueRotate(col,uHue),0.);',
    '  col=1.-exp(-col*uExposure*uFade);',
    '  float lum=dot(col,vec3(.299,.587,.114)); col=max(mix(vec3(lum),col,1.4*uSat),0.);',
    '  col=pow(col,vec3(1.05));',
    '  vec2 v=fc/uRes-.5; col*=1.-.35*dot(v,v)*2.;',
    '  col=1.-(1.-clamp(col,0.,1.))*(1.-uBg);',
    '  col+=(hash12(fc+fract(t*7.13)*517.)-.5)*uGrain*.07*uFade;',
    '  gl_FragColor=vec4(clamp(col,0.,1.),1.);',
    '}'
  ].join('\n');

  /* ---------- renderer ---------- */

  function compile(gl, type, src) {
    var sh = gl.createShader(type);
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      throw new Error('Sclimmer shader error: ' + gl.getShaderInfoLog(sh));
    }
    return sh;
  }

  function Sclimmer(canvas, opts) {
    opts = opts || {};
    this.canvas = canvas;
    this.settings = Object.assign({}, DEFAULTS, opts.settings || {});
    this.maxPixels = opts.maxPixels || 2600000; // live-preview budget
    this.animating = false;
    this._raf = 0;
    this._t0 = performance.now();
    this._timeOffset = 0;

    var gl = canvas.getContext('webgl', { preserveDrawingBuffer: true, antialias: false });
    if (!gl) throw new Error('WebGL is not available');
    this.gl = gl;

    var prog = gl.createProgram();
    gl.attachShader(prog, compile(gl, gl.VERTEX_SHADER, VERT));
    gl.attachShader(prog, compile(gl, gl.FRAGMENT_SHADER, FRAG));
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog));
    gl.useProgram(prog);
    this.prog = prog;

    var buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    var loc = gl.getAttribLocation(prog, 'aPos');
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);

    this.u = {};
    var names = ['uRes', 'uTime', 'uBandCount', 'uBandA', 'uBandB', 'uBandC', 'uBandD',
      'uBokehCount', 'uBokehA', 'uBokehHue',
      'uDispersion', 'uGlow', 'uBokehAmt', 'uExposure', 'uHue', 'uGrain',
      'uWave', 'uAngle', 'uZoom', 'uSat', 'uPalMix', 'uC1', 'uC2', 'uC3', 'uBg',
      'uBandE', 'uTaper', 'uTwist', 'uDepth', 'uFade'];
    for (var i = 0; i < names.length; i++) {
      var n = names[i];
      var arr = /^u(Band|Bokeh)(A|B|C|D|E|Hue)$/.test(n) ? n + '[0]' : n;
      this.u[n] = gl.getUniformLocation(prog, arr);
    }

    this.setSeed(opts.seed != null ? opts.seed : 'sclimmer');
    if (opts.motion) this._initMotion(opts.motion);
    if (opts.animate || opts.motion) this.start(); else this.render();
  }

  Sclimmer.prototype.setSeed = function (seed) {
    this.params = generate(seed);
    this._upload();
    if (!this.animating) this.render();
  };

  Sclimmer.prototype.set = function (settings) {
    Object.assign(this.settings, settings);
    this._upload();
    if (!this.animating) this.render();
  };

  Sclimmer.prototype._upload = function () {
    var gl = this.gl, u = this.u, P = this.params, S = this.settings;
    var L = layout(P, S), shaped = L.bands;

    var A = [], B = [], C = [], D = [], E = [];
    P.bands.forEach(function (b, i) {
      var sb = shaped[i];
      A.push(sb.cx, sb.cy, sb.radius, b.width * sb.widthScale * S.thickness);
      B.push(b.intensity, b.hotspot, b.hotspotWidth, b.seed);
      C.push(b.warpAmp, b.warpFreq, 1, b.disp);
      D.push(sb.adx, sb.ady, b.split, b.speed);
      E.push(b.twistFreq, b.twistPhase, b.depth, 1e4);
    });
    gl.uniform4fv(u.uBandA, A); gl.uniform4fv(u.uBandB, B);
    gl.uniform4fv(u.uBandC, C); gl.uniform4fv(u.uBandD, D); gl.uniform4fv(u.uBandE, E);
    gl.uniform1i(u.uBandCount, L.count);

    var KA = [], KH = [];
    P.bokeh.forEach(function (k) { KA.push(k.x, k.y, k.radius, k.intensity); KH.push(k.hue); });
    gl.uniform4fv(u.uBokehA, KA); gl.uniform1fv(u.uBokehHue, KH);
    gl.uniform1i(u.uBokehCount, P.bokehCount);

    gl.uniform1f(u.uDispersion, S.dispersion);
    gl.uniform1f(u.uGlow, S.glow);
    gl.uniform1f(u.uBokehAmt, S.bokeh);
    gl.uniform1f(u.uExposure, S.exposure);
    // the seed's own tint only applies to the natural spectrum
    gl.uniform1f(u.uHue, (S.hue + P.tint * (1 - S.palette)) * Math.PI / 180);
    gl.uniform1f(u.uGrain, S.grain);
    gl.uniform1f(u.uWave, S.wave);
    gl.uniform1f(u.uTaper, S.taper);
    gl.uniform1f(u.uTwist, S.twist);
    gl.uniform1f(u.uDepth, S.depth);
    gl.uniform1f(u.uFade, 1);
    gl.uniform1f(u.uAngle, S.angle * Math.PI / 180);
    gl.uniform1f(u.uZoom, Math.max(S.zoom, 0.05));
    gl.uniform1f(u.uSat, S.saturation);
    gl.uniform1f(u.uPalMix, S.palette);
    gl.uniform3fv(u.uC1, hexToRgb(S.color1, true));
    gl.uniform3fv(u.uC2, hexToRgb(S.color2, true));
    gl.uniform3fv(u.uC3, hexToRgb(S.color3, true));
    gl.uniform3fv(u.uBg, hexToRgb(S.background, false));
  };

  Sclimmer.prototype._fit = function () {
    var c = this.canvas;
    var dpr = Math.min(global.devicePixelRatio || 1, 2);
    var w = c.clientWidth * dpr, h = c.clientHeight * dpr;
    var scale = Math.min(1, Math.sqrt(this.maxPixels / Math.max(1, w * h)));
    w = Math.max(1, Math.round(w * scale)); h = Math.max(1, Math.round(h * scale));
    if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
  };

  Sclimmer.prototype._time = function () {
    if (!this.animating) return this.settings.time + this._timeOffset;
    return this.settings.time + this._timeOffset + (performance.now() - this._t0) / 1000 * this.settings.speed;
  };

  // this.post, if set, wraps every frame: begin() can redirect the light into a
  // framebuffer, end() composites it to the screen (see glass.js).
  Sclimmer.prototype._draw = function (w, h, time) {
    var gl = this.gl;
    if (this.post) this.post.begin(w, h);
    gl.viewport(0, 0, w, h);
    gl.uniform2f(this.u.uRes, w, h);
    gl.uniform1f(this.u.uTime, time);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    if (this.post) { this.post.end(w, h); gl.useProgram(this.prog); }
  };

  Sclimmer.prototype.render = function () {
    this._fit();
    this._draw(this.canvas.width, this.canvas.height, this._time());
  };

  Sclimmer.prototype.start = function () {
    if (this.animating) return;
    this.animating = true;
    this._t0 = performance.now();
    var self = this;
    (function loop(now) {
      if (!self.animating) return;
      if (self.motion) self._motionFrame(now); else self.render();
      self._raf = requestAnimationFrame(loop);
    })(performance.now());
  };

  Sclimmer.prototype.stop = function () {
    if (!this.animating) return;
    if (this.motion) {
      this.motion.last = 0;
      this.animating = false;
      cancelAnimationFrame(this._raf);
      return;
    }
    // freeze on the current frame
    this._timeOffset += (performance.now() - this._t0) / 1000 * this.settings.speed;
    this.animating = false;
    cancelAnimationFrame(this._raf);
    this.render();
  };

  // Forget time accumulated by animating, so the "time" setting alone picks the frame.
  Sclimmer.prototype.resetTime = function () {
    this._timeOffset = 0;
    this._t0 = performance.now();
    if (!this.animating) this.render();
  };

  // Render one frame at an exact pixel size and return an image blob.
  Sclimmer.prototype.toBlob = function (width, height, type, quality) {
    var self = this, c = this.canvas;
    var wasAnimating = this.animating;
    var time = this._time();
    if (wasAnimating) {
      this._timeOffset = time - this.settings.time;
      this.animating = false;
      cancelAnimationFrame(this._raf);
    }
    var max = this.gl.getParameter(this.gl.MAX_RENDERBUFFER_SIZE);
    var s = Math.min(1, max / Math.max(width, height));
    c.width = Math.round(width * s); c.height = Math.round(height * s);
    this._draw(c.width, c.height, time);
    return new Promise(function (resolve) {
      c.toBlob(function (blob) {
        if (wasAnimating) self.start(); else self.render();
        resolve(blob);
      }, type || 'image/png', quality);
    });
  };

  Sclimmer.prototype.destroy = function () {
    this.animating = false;
    cancelAnimationFrame(this._raf);
    var ext = this.gl.getExtension('WEBGL_lose_context');
    if (ext) ext.loseContext();
  };

  /* ---------- motion: intro from black, then one continuous drift ---------- */
  // Each scene is a seed plus a palette. Bands are kept as anchor / tangent
  // angle / signed curvature, which interpolate smoothly (circle centers don't:
  // they fly off to infinity as an arc straightens). The picture follows a
  // Catmull-Rom curve through an endless chain of random scenes, so it never
  // holds, eases to a stop, or pulses; the whole frame also turns at a steady rate.

  var TAU = Math.PI * 2;
  var MOTION_PALETTES = [
    ['#ff8a3d', '#ff2e6e', '#7b2cff'],  // sunset
    ['#ff4fa3', '#9b3cff', '#2e6bff'],  // magenta to blue
    ['#3de0ff', '#4a5bff', '#c02cff'],  // ice
    ['#ffb03d', '#ff3d5a', '#c42cff'],  // ember
    ['#5cffc8', '#2ea0ff', '#7b2cff']   // aurora
  ];
  // Values that move between scenes. Everything else about a band (noise seed,
  // twist, split...) stays fixed, so the texture inside it doesn't stream along.
  var BAND_KEYS = ['ax', 'ay', 'psi', 'k', 'width', 'intensity', 'hotspot', 'hotspotWidth', 'depth', 'warpAmp'];
  var BOKEH_KEYS = ['x', 'y', 'radius', 'intensity', 'hue'];

  function wrapPi(a) { return a - TAU * Math.floor((a + Math.PI) / TAU); }
  function clamp01(x) { return Math.min(1, Math.max(0, x)); }
  function smoother(x) { x = clamp01(x); return x * x * x * (x * (x * 6 - 15) + 10); }
  function catmull(p0, p1, p2, p3, t) {
    return 0.5 * (2 * p1 + (p2 - p0) * t + (2 * p0 - 5 * p1 + 4 * p2 - p3) * t * t + (3 * p1 - p0 - 3 * p2 + p3) * t * t * t);
  }

  function sceneState(seed, colors, S) {
    var P = generate(seed), L = layout(P, S);
    return {
      bands: P.bands.map(function (b, i) {
        var g = L.bands[i];
        return {
          ax: g.ax, ay: g.ay, psi: Math.atan2(-g.nx, g.ny), k: 1 / g.radius,
          width: b.width * g.widthScale, intensity: i < L.count ? b.intensity : 0,
          hotspot: b.hotspot, hotspotWidth: b.hotspotWidth, depth: b.depth, warpAmp: b.warpAmp
        };
      }),
      bokeh: P.bokeh.map(function (k, i) {
        return { x: k.x, y: k.y, radius: k.radius, intensity: i < P.bokehCount ? k.intensity : 0, hue: k.hue };
      }),
      colors: colors.map(function (c) { return hexToRgb(c, true); })
    };
  }

  // Rewrite scene B so its band angles continue on from scene A. A band turned
  // by 180° traces the same arc with curvature negated, so turn the shorter way.
  function alignScene(A, B) {
    B.bands.forEach(function (b, i) {
      var a = A.bands[i], d = wrapPi(b.psi - a.psi);
      if (Math.abs(d) > Math.PI / 2) { d = wrapPi(d + Math.PI); b.k = -b.k; b.hotspot = -b.hotspot; }
      b.psi = a.psi + d;
    });
    return B;
  }

  Sclimmer.prototype._initMotion = function (m) {
    m = m === true ? {} : m;
    var S = this.settings;
    var first = sceneState(this.params.seed, [S.color1, S.color2, S.color3], S);
    this.motion = {
      segment: m.segment || 55,  // seconds to travel from one scene to the next
      spin: m.spin != null ? m.spin : 0.18,  // degrees per second the frame turns
      intro: m.intro !== false,
      palettes: m.palettes || MOTION_PALETTES, pi: 0,
      clock: 0, last: 0, segStart: 0,
      fixed: this.params.bands,  // per-band identity (noise seed, twist...) from the first seed
      keys: [first, first]
    };
    this._pushScene(); this._pushScene();
  };

  Sclimmer.prototype._pushScene = function () {
    var M = this.motion, pi = M.pi;
    if (M.palettes.length > 1) while (pi === M.pi) pi = Math.floor(Math.random() * M.palettes.length);
    M.pi = pi;
    var seed = Math.random().toString(36).slice(2, 9);
    M.keys.push(alignScene(M.keys[M.keys.length - 1], sceneState(seed, M.palettes[pi], this.settings)));
  };

  Sclimmer.prototype._motionFrame = function (now) {
    var M = this.motion, S = this.settings, gl = this.gl, u = this.u;
    // own clock with a capped step, so a backgrounded tab doesn't skip ahead
    M.clock += M.last ? Math.min((now - M.last) / 1000, 0.1) : 0;
    M.last = now;
    var T = M.clock;

    while (T - M.segStart >= M.segment) { M.keys.shift(); this._pushScene(); M.segStart += M.segment; }
    var t = (T - M.segStart) / M.segment, K = M.keys;
    var at = function (get, key) { return catmull(get(K[0])[key], get(K[1])[key], get(K[2])[key], get(K[3])[key], t); };

    var A = [], B = [], C = [], D = [], E = [];
    M.fixed.forEach(function (f, i) {
      var b = function (s) { return s.bands[i]; };
      var k = at(b, 'k');
      var sg = k < 0 ? -1 : 1, R = 1 / Math.max(Math.abs(k), 0.008);
      var psi = at(b, 'psi'), nx = -Math.sin(psi) * sg, ny = Math.cos(psi) * sg;
      var ax = at(b, 'ax'), ay = at(b, 'ay');

      // intro: every band draws in at once
      var front = 1e4;
      if (M.intro) {
        var e = (T - 0.3) / 3.5;
        front = e < 1 ? -5 + 10 * (1 - Math.pow(1 - clamp01(e), 3))
          : Math.min(1e4, 5 + Math.pow((e - 1) * 3.5, 2) * 30);
      }

      A.push(ax + nx * R, ay + ny * R, R, Math.max(at(b, 'width'), 0.005) * S.thickness);
      B.push(Math.max(at(b, 'intensity'), 0), at(b, 'hotspot'), Math.max(at(b, 'hotspotWidth'), 0.3), f.seed);
      C.push(Math.max(at(b, 'warpAmp'), 0), f.warpFreq, sg, f.disp);
      D.push(-nx, -ny, f.split, f.speed);
      E.push(f.twistFreq, f.twistPhase, clamp01(at(b, 'depth')), front);
    });
    gl.uniform4fv(u.uBandA, A); gl.uniform4fv(u.uBandB, B);
    gl.uniform4fv(u.uBandC, C); gl.uniform4fv(u.uBandD, D); gl.uniform4fv(u.uBandE, E);
    gl.uniform1i(u.uBandCount, MAX_BANDS);

    var KA = [], KH = [];
    for (var j = 0; j < MAX_BOKEH; j++) {
      var kb = function (s) { return s.bokeh[j]; };
      KA.push(at(kb, 'x'), at(kb, 'y'), Math.max(at(kb, 'radius'), 0.03), Math.max(at(kb, 'intensity'), 0));
      KH.push(clamp01(at(kb, 'hue')));
    }
    gl.uniform4fv(u.uBokehA, KA); gl.uniform1fv(u.uBokehHue, KH);
    gl.uniform1i(u.uBokehCount, MAX_BOKEH);

    [u.uC1, u.uC2, u.uC3].forEach(function (loc, c) {
      var col = function (s) { return s.colors[c]; };
      gl.uniform3f(loc, Math.max(at(col, 0), 0), Math.max(at(col, 1), 0), Math.max(at(col, 2), 0));
    });
    gl.uniform1f(u.uPalMix, 1);
    gl.uniform1f(u.uHue, S.hue * Math.PI / 180);
    gl.uniform1f(u.uAngle, (S.angle + M.spin * T) * Math.PI / 180);
    gl.uniform1f(u.uZoom, Math.max(S.zoom, 0.05));
    gl.uniform1f(u.uFade, M.intro ? smoother(T / 3.5) : 1);

    this._fit();
    // shader time stays frozen: its time terms shimmer and stream light along the bands
    this._draw(this.canvas.width, this.canvas.height, 0);
  };

  Sclimmer.generate = generate;
  Sclimmer.DEFAULTS = DEFAULTS;

  /* ---------- auto-embed for [data-sclimmer] ---------- */

  function autoMount() {
    var els = document.querySelectorAll('[data-sclimmer]:not([data-sclimmer-mounted])');
    Array.prototype.forEach.call(els, function (el) {
      el.setAttribute('data-sclimmer-mounted', '');
      if (getComputedStyle(el).position === 'static') el.style.position = 'relative';
      var canvas = document.createElement('canvas');
      canvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;display:block;z-index:0;';
      el.insertBefore(canvas, el.firstChild);
      var settings = {};
      try { settings = JSON.parse(el.getAttribute('data-settings') || '{}'); } catch (e) { /* ignore */ }
      try {
        var inst = new Sclimmer(canvas, {
          seed: el.getAttribute('data-sclimmer') || 'sclimmer',
          animate: el.hasAttribute('data-animate'),
          motion: el.hasAttribute('data-motion'),
          settings: settings,
          maxPixels: 1500000
        });
        el.sclimmer = inst;
        if (global.ResizeObserver) new ResizeObserver(function () { if (!inst.animating) inst.render(); }).observe(el);
      } catch (e) {
        el.style.background = 'radial-gradient(ellipse at 60% 60%, #6a3cff55, #ff4fa333 40%, #000 75%)';
      }
    });
  }

  if (typeof document !== 'undefined') {
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', autoMount);
    else autoMount();
  }
  Sclimmer.mount = autoMount;

  global.Sclimmer = Sclimmer;
})(typeof window !== 'undefined' ? window : this);
