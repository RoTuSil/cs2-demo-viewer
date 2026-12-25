
in vec3 vWorld, vNormal, vTangent, vBitangent; in vec2 vUv, vLight; in vec4 vColor, vLayer, vUvs;
uniform sampler2D tColor, tNormal, tAo, tMetal, tTint, tGlow, tColor2, tNormal2, tBlend, tLight, tLightDir, tLightSun;
#ifdef LAYERS
  uniform vec3 uSeam;
#endif
#ifdef BEHIND
  uniform sampler2D tDeep; uniform vec4 uBehind[2];
  #ifdef SHINING
    uniform samplerCube tAround; uniform vec4 uShining[2];
  #endif
#endif
flat in vec3 vTint; uniform vec3 uTint1, uTint2; uniform float uCut, uSoft, uMetal, uOpacity; uniform vec4 uGlow; uniform vec2 uShine;
#ifdef WATER
  uniform vec3 uWater; uniform float uTime;
#endif
#ifdef GLASS
  uniform vec2 uClear;
#endif
#ifdef FILM
  uniform vec4 uFilm; uniform float uTime;
#endif
#ifdef THROUGH
  uniform sampler2D tThrough;
#endif
#ifdef DETAIL
  uniform sampler2D tDetail, tDetailMask; uniform vec4 uDetailUv; uniform vec2 uDetail;
#endif
#ifdef DECAL
  uniform sampler2D tDecal;
#endif
#ifdef BEAM
  uniform vec4 uFace, uFade, uMasks[3]; uniform float uBoost, uTime;
#endif
out vec4 outColor;
#ifdef STREWN
  flat in float vFade;
#endif

#ifdef WEATHER
/** Weather that was laid over the map: what is left of its light and how grey the sky is; the colour of the clouds and how far they have drifted;
    how wet the ground is, how much of it lies under water, how much snow lies on it, and how hard it rains; and how rain and snow fall. */
uniform vec4 uLit, uDull, uSoak; uniform mat4 uOpenMatrix; uniform highp sampler2DShadow tOpen;
vec3 dimmed(vec3 c) { return mix(c, vec3(dot(c, vec3(0.2125, 0.7154, 0.0721))), uLit.a * 0.55) * uLit.rgb; }
float wHash(vec2 p) { vec3 q = fract(p.xyx * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float wNoise(vec2 p) { vec2 i = floor(p), f = p - i; f = f * f * (3.0 - 2.0 * f); return mix(mix(wHash(i), wHash(i + vec2(1.0, 0.0)), f.x), mix(wHash(i + vec2(0.0, 1.0)), wHash(i + 1.0), f.x), f.y); }
float wClouds(vec2 p) { return wNoise(p) * 0.5 + wNoise(p * 2.03 + 17.1) * 0.27 + wNoise(p * 4.11 + 5.3) * 0.15 + wNoise(p * 8.3 + 1.7) * 0.08; }
/** How much of what falls from the sky reaches a spot: the map was drawn once from where the rain comes. */
float openAbove(vec3 p) {
  vec3 c = (uOpenMatrix * vec4(p, 1.0)).xyz * 0.5 + 0.5;
  if (c.x < 0.0 || c.y < 0.0 || c.x > 1.0 || c.y > 1.0) return 1.0;
  vec2 px = 2.6 / vec2(textureSize(tOpen, 0)); float r = 0.0;
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) r += texture(tOpen, vec3(c.xy + vec2(float(x) + 0.35 * float(y), float(y) - 0.35 * float(x)) * px, c.z));
  return r / 9.0;
}
/** Where water stands on level ground, from 0 to 1. */
float puddleAt(vec2 p) { float n = wClouds(p * 0.31) + (wNoise(p * 5.7) - 0.5) * 0.05; return smoothstep(1.0 - uSoak.y - 0.05, 1.0 - uSoak.y + 0.035, n * 1.35 - 0.12); }
/** Rings that drops leave on water: how the surface leans. */
vec2 wRings(vec2 p, float time) {
  vec2 sum = vec2(0.0);
  for (int k = 0; k < 3; k++) {
    vec2 q = p * (3.1 + 1.3 * float(k)) + float(k) * 7.7, i = floor(q), f = q - i; float h = wHash(i + float(k) * 31.0), t = time * (1.1 + 0.5 * h) + h * 9.0, n = floor(t); t -= n;
    if (wHash(i + n * 1.7 + 3.0) > uSoak.w * 1.15) continue;
    vec2 d = f - (0.3 + 0.4 * vec2(wHash(i + n * 3.1), wHash(i + n * 5.3 + 9.0))); float l = length(d), r = t * 0.42, w = (l - r) * 34.0;
    sum += d / max(l, 1e-3) * sin(w) * exp(-w * w * 0.09) * (1.0 - t) * smoothstep(0.5, 0.36, l);
  }
  return sum;
}
float skyish = 0.0; // how much of a film of water lies on a surface under the open sky
/** Rain and snow on a surface. `hold`: how much of either stays on it. */
void weathered(inout vec3 albedo, inout vec3 n, inout float rough, inout float metal, inout float ao, vec3 N, vec3 p, float hold, float time) {
  float far = distance(p, cameraPosition), up = N.y; if (hold < 1.0) hold *= smoothstep(0.8, 1.7, far); // not on the hands in front of the camera
  // The edge of what is dry under a roof wanders a little, as wind and splashes make it.
  vec2 stray = (vec2(wNoise(p.xz * 1.1 + p.y), wNoise(p.zx * 1.1 + 31.0 - p.y)) - 0.5) * 0.9 + (vec2(wNoise(p.xz * 5.3), wNoise(p.zx * 5.3 + 13.0)) - 0.5) * 0.3;
  float open = hold > 0.0 ? openAbove(p + N * 0.14 + vec3(stray.x, 0.05, stray.y) * smoothstep(0.3, 0.9, up)) : 0.0; if (open <= 0.0) return;
  if (uSoak.x > 0.0) {
    // Walls are damp all over and a little uneven. Only here and there water has left a track, wide or narrow, and what runs down shows as a faint gleam in it.
    float level = smoothstep(0.35, 0.9, up), along = abs(N.x) > abs(N.z) ? p.z : p.x, bent = along + 0.16 * wNoise(vec2(along * 0.8, p.y * 0.9)), damp = wNoise(vec2(along * 0.7, p.y * 0.6) + 5.0);
    float track = smoothstep(0.53, 0.80, wNoise(vec2(bent * 2.3, p.y * 0.13 + 3.0)) * 0.62 + wNoise(vec2(bent * 8.5, p.y * 0.30)) * 0.38) * (0.45 + 0.55 * damp), gleam_ = track * smoothstep(0.45, 0.8, wNoise(vec2(bent * 19.0, p.y * 1.3 + time * 0.55))) * smoothstep(16.0, 5.0, far);
    float wet = uSoak.x * hold * smoothstep(0.0, 0.7, open - 0.25 * wNoise(p.xz * 3.1 + p.y * 2.0)) * mix(0.27 + 0.16 * damp + 0.34 * track, 1.0, level) * (up < -0.2 ? 0.0 : 1.0);
    float soft = clamp((rough - 0.3) * 1.7, 0.0, 1.0) * (1.0 - metal); skyish = wet * level * open;
    albedo = mix(albedo, pow(max(albedo, vec3(0.0)), vec3(1.22)) * 0.62, wet * soft); rough = mix(rough, 0.1 + rough * 0.36, min(wet * 0.85 + gleam_ * 0.45 * uSoak.w * hold * open * (1.0 - level), 0.9));
    float pool = up > 0.94 ? puddleAt(p.xz) * smoothstep(0.94, 0.985, up) * smoothstep(0.45, 0.8, open) * hold : 0.0;
    if (pool > 0.0) { albedo *= 1.0 - 0.45 * pool; n = normalize(mix(n, N, pool)); rough = mix(rough, 0.03, pool); metal *= 1.0 - pool; ao = mix(ao, 1.0, pool); }
    if (uSoak.w > 0.0 && level > 0.0 && far < 14.0) { vec2 r = wRings(p.xz, time) * smoothstep(14.0, 3.0, far) * level * (0.05 + 0.34 * pool); n = normalize(n + vec3(r.x, 0.0, r.y) * wet); }
  }
  if (uSoak.z > 0.0) {
    float much = uSoak.z, big = wClouds(p.xz * 0.45 + p.y * 0.2), fine = wNoise(p.xz * 23.0 + p.y * 9.0);
    float lies = smoothstep(0.25, 0.8, up * 0.7 + n.y * 0.3) * open * hold, grain = wNoise(p.xz * 6.1 + 3.0) * 0.6 + fine * 0.4, cover = smoothstep(0.22, 0.6, lies * (0.2 + much * 1.15) - (1.0 - much) * (0.75 - big) * 0.9 + (grain - 0.5) * 0.34 + (n.y - up) * 0.35 - dot(albedo, vec3(0.05)));
    if (cover > 0.0) {
      vec2 e = vec2(0.06, 0.0); float a = wClouds(p.xz * 1.9), b = wNoise(p.xz * 31.0); vec3 bump = normalize(N + vec3(a - wClouds((p.xz + e) * 1.9), 0.0, a - wClouds((p.xz + e.yx) * 1.9)) * 2.2 + vec3(b - 0.5, 0.0, wNoise(p.zx * 31.0 + 7.0) - 0.5) * 0.16 * clamp(1.0 - far / 14.0, 0.0, 1.0));
      albedo = mix(albedo, vec3(0.80, 0.845, 0.90) * (0.84 + 0.08 * fine + 0.1 * a), cover); n = normalize(mix(n, bump, cover)); metal *= 1.0 - cover; ao = mix(ao, 1.0, cover * 0.7);
      rough = mix(rough, wHash(floor(p.xz * 160.0)) > 0.985 && far < 9.0 ? 0.16 : 0.72, cover);
    }
  }
}
/** Clouds that cover the sky, seen in a direction. */
vec3 overcast(vec3 d, vec3 clear) {
  float up = max(d.y, 0.0); vec3 grey = uDull.rgb * mix(0.72, 1.12, smoothstep(0.0, 0.7, up));
  return mix(clear, grey, uLit.a);
}
#else
vec3 dimmed(vec3 c) { return c; }
#endif

precision highp sampler3D;
uniform mediump sampler2DArray tProbes, tCubes; uniform highp sampler2D tVolumes; uniform sampler3D tWhere; uniform vec4 uProbeSize, uWhere; uniform vec2 uCubes;
/** The volume a fixed spot belongs to, or -1. */
int volumeAt(vec3 p) {
  ivec3 c = ivec3(floor((p - uWhere.xyz) * uWhere.w)), n = textureSize(tWhere, 0);
  if (any(lessThan(c, ivec3(0))) || any(greaterThanEqual(c, n))) return -1;
  int i = int(texelFetch(tWhere, c, 0).r * 255.0 + 0.5);
  return i == 255 ? -1 : i;
}
/** Light arriving at a surface: one colour per direction, mixed by how far the surface faces it. */
vec3 probeLight(vec3 world, vec3 n, int i) {
  vec4 p = vec4(world + n * 0.08, 1.0);
  vec3 q = clamp(vec3(dot(texelFetch(tVolumes, ivec2(0, i), 0), p), dot(texelFetch(tVolumes, ivec2(1, i), 0), p), dot(texelFetch(tVolumes, ivec2(2, i), 0), p)), 0.0, 1.0);
  vec3 size = texelFetch(tVolumes, ivec2(3, i), 0).xyz, c = texelFetch(tVolumes, ivec2(4, i), 0).xyz + clamp(q * size, vec3(0.5), size - 0.5);
  float z = c.z - 0.5, z0 = floor(z), f = z - z0;
  vec3 g = n.zxy, w = g * g; // the game's axes: Z up
  vec3 sum = vec3(0.0);
  for (int a = 0; a < 3; a++) {
    float face = float(g[a] < 0.0 ? a + 3 : a) * uProbeSize.z;
    sum += w[a] * mix(textureLod(tProbes, vec3(c.xy / uProbeSize.xy, face + z0), 0.0).rgb, textureLod(tProbes, vec3(c.xy / uProbeSize.xy, face + z0 + 1.0), 0.0).rgb, f);
  }
  return dimmed(sum);
}
/** One of the baked reflections; the six sides of each lie behind one another. */
vec3 cubeColor(vec3 d, float cube, float lod) {
  vec3 g = d.zxy, a = abs(g); float side; vec2 s; float m;
  if (a.x >= a.y && a.x >= a.z) { m = a.x; side = g.x > 0.0 ? 0.0 : 1.0; s = vec2(g.x > 0.0 ? -g.z : g.z, -g.y); }
  else if (a.y >= a.z) { m = a.y; side = g.y > 0.0 ? 2.0 : 3.0; s = vec2(g.x, g.y > 0.0 ? g.z : -g.z); }
  else { m = a.z; side = g.z > 0.0 ? 4.0 : 5.0; s = vec2(g.z > 0.0 ? g.x : -g.x, -g.y); }
  float edge = 0.5 * exp2(ceil(lod)) / uCubes.x;
  return dimmed(textureLod(tCubes, vec3(clamp(s / m * 0.5 + 0.5, edge, 1.0 - edge), cube * 6.0 + side), lod).rgb);
}
/** What a surface mirrors: seen from the middle of its volume and moved onto the volume's walls. */
vec3 reflection(vec3 p, vec3 r, vec3 n, float rough, vec3 ambient, int i) {
  vec4 at = texelFetch(tVolumes, ivec2(5, i), 0), A = texelFetch(tVolumes, ivec2(0, i), 0), B = texelFetch(tVolumes, ivec2(1, i), 0), C = texelFetch(tVolumes, ivec2(2, i), 0), w = vec4(p, 1.0);
  vec3 q = clamp(vec3(dot(A, w), dot(B, w), dot(C, w)), 0.001, 0.999), d = vec3(dot(A.xyz, r), dot(B.xyz, r), dot(C.xyz, r)), t = (step(0.0, d) - q) / (abs(d) + 1e-7) * sign(d + 1e-9);
  vec3 way = mix(normalize(p + r * min(min(t.x, t.y), t.z) - at.xyz), r, rough * rough);
  float last = uCubes.y - 1.0; vec3 c = cubeColor(way, at.w, sqrt(rough) * last);
  // The picture was taken in the middle of the volume. The rougher the surface, the more it follows the light at this very spot.
  const vec3 L = vec3(0.2125, 0.7154, 0.0721);
  return c * mix(1.0, clamp(dot(ambient, L) / max(dot(cubeColor(n, at.w, last), L), 1e-3), 0.0, 3.0), clamp(rough * 1.4, 0.0, 1.0));
}
uniform vec3 uSunDir, uSunColor, uSkyUp, uSkyDown, uSkyScale;
uniform vec2 uSkyTurn;
uniform vec4 uHaze, uHazeRise, uHazeColor, uFog, uFogRise; // start, 1 / range, exponent, and for the sky's fog how sharp it gets
uniform highp sampler2DShadow tSunDepth;
uniform mat4 uSunMatrix;
uniform samplerCube tSky;
uniform vec4 uFires[4], uFlash[3]; // place and strength of burning ground, and of shots and explosions

vec3 decodeNormal(vec2 rg) {
  vec2 e = rg * 2.0 - 1.0;
  vec2 v = vec2(e.x + e.y, e.x - e.y) * 0.5;
  return normalize(vec3(v, max(1.0 - abs(v.x) - abs(v.y), 1e-3)));
}

float sunShadow(vec3 p, vec3 n) {
  vec4 s = uSunMatrix * vec4(p + n * 0.05, 1.0);
  vec3 c = s.xyz / s.w * 0.5 + 0.5;
  if (c.x < 0.0 || c.y < 0.0 || c.x > 1.0 || c.y > 1.0) return 1.0;
  c.z -= 0.0004;
  vec2 px = 1.0 / vec2(textureSize(tSunDepth, 0));
  float r = 0.0;
  for (int i = 0; i < 4; i++) r += texture(tSunDepth, vec3(c.xy + (vec2(i & 1, i >> 1) - 0.5) * px * 1.5, c.z));
  return r * 0.25;
}

// The sky cube is stored in the game's axes (Z up).
vec3 skyColor(vec3 d, float lod) { vec3 g = d.zxy; g.xy = vec2(uSkyTurn.x * g.x + uSkyTurn.y * g.y, uSkyTurn.x * g.y - uSkyTurn.y * g.x); vec3 c = textureLod(tSky, g, lod).rgb * uSkyScale;
  #ifdef MOVING
    c *= 1.0 + 0.55 * uFine.w;
  #endif
  #ifdef WEATHER
    c = overcast(d, c * uLit.rgb);
  #endif
  return c; }

/** Colour and strength of a shot or an explosion. What counts from 100 is electric, and blue. */
vec3 flashTone(float w) { return w > 100.0 ? vec3(0.34, 0.66, 1.0) * (w - 100.0) : vec3(1.0, 0.72, 0.42) * w; }

/** Light of nearby fires on a surface. */
vec3 fireLight(vec3 p, vec3 n) {
  float s = 0.0;
  for (int i = 0; i < 4; i++) {
    if (uFires[i].w <= 0.0) continue;
    vec3 d = uFires[i].xyz - p; float l = length(d), edge = clamp(1.0 - pow(l / 9.0, 4.0), 0.0, 1.0);
    s += uFires[i].w * (max(dot(n, d / max(l, 0.05)), 0.0) * 0.85 + 0.15) * edge * edge / (0.35 + l * l * 0.55);
  }
  vec3 f = vec3(1.0, 0.66, 0.29) * s * 1.15;
  for (int i = 0; i < 3; i++) {
    if (uFlash[i].w <= 0.0) break;
    vec3 d = uFlash[i].xyz - p; float l = length(d), edge = clamp(1.0 - pow(l / 11.0, 4.0), 0.0, 1.0);
    f += flashTone(uFlash[i].w) * (max(dot(n, d / max(l, 0.05)), 0.0) * 0.85 + 0.15) * edge * edge / (0.25 + l * l * 0.7);
  }
  return f;
}

#ifdef WEATHER
uniform vec4 uFine; // x: everything as fine as it gets, whatever it costs; y: how deep stones are; z: how many lamps
/** Light of the lamps that hang on walls and between houses. What each of them sees was drawn once, so it ends at walls; what stands in the picture is followed on top of that. */
uniform vec4 uLampAt[8], uLampWay[8], uLampColor[8]; uniform mat4 uLampInto[8]; uniform highp sampler2DArrayShadow tLamps;
float lampSees(int i, vec3 p) { vec4 q = uLampInto[i] * vec4(p, 1.0); if (q.w <= 0.0) return 0.0; vec3 c = q.xyz / q.w * 0.5 + 0.5; if (any(lessThan(c.xy, vec2(0.0))) || any(greaterThan(c.xy, vec2(1.0)))) return 0.0; c.z -= 0.0006 / max(q.w, 0.3); return texture(tLamps, vec4(c.xy, uLampWay[i].w, c.z)); }
/** How much of a lamp arrives at a spot, without looking for anything in the way. */
float lampFalls(int i, vec3 d, float l) { float e = clamp(1.0 - pow(l / uLampAt[i].w, 4.0), 0.0, 1.0); return e * e / (0.12 + l * l) * smoothstep(0.26, 0.62, dot(-d, uLampWay[i].xyz)); }
/** The same for the air and what hangs in it. */
vec3 lampAir(vec3 p) { vec3 sum = vec3(0.0); int count = int(uFine.z); for (int i = 0; i < count; i++) { vec3 d = uLampAt[i].xyz - p; float l = length(d); if (l > uLampAt[i].w) continue; d /= max(l, 0.02); float e = lampFalls(i, d, l); if (e > 0.001) sum += uLampColor[i].rgb * e * lampSees(i, p); } return sum; }
/** Flashbangs: place and strength. What each of them sees was drawn into a cube when it went off, so its light stops at walls; a little of it comes around corners. */
uniform vec4 uBang[2]; uniform highp samplerCubeArrayShadow tBangs;
float bangSees(int i, vec3 d) { vec3 a = abs(d); float z = max(max(a.x, a.y), max(a.z, 0.081)); return texture(tBangs, vec4(d, float(i)), (90.08 / 89.92 - 14.4 / (89.92 * z)) * 0.5 + 0.5); }
vec3 bangLight(vec3 p, vec3 n) {
  float sum = 0.0;
  for (int i = 0; i < 2; i++) {
    if (uBang[i].w <= 0.0) continue;
    vec3 to = p - uBang[i].xyz; float l = length(to); if (l > 80.0) continue;
    float nl = dot(n, n) < 0.01 ? 0.7 : dot(n, -to / max(l, 0.05)), direct = 0.0, around = 0.0; to += n * (0.02 + 0.014 * l);
    #ifdef IN_VERTEX
      float dice = 0.3;
    #else
      float dice = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    #endif
    // Four places close by for the edge of the shadow, and four far apart for the light that comes back from walls and floor.
    float s = sin(dice * 6.2832), c = cos(dice * 6.2832); mat2 turn = mat2(c, s, -s, c);
    for (int k = 0; k < 4; k++) {
      vec3 o = vec3(k == 0 || k == 3 ? 1.0 : -1.0, k < 2 ? 1.0 : -1.0, float(k & 1) * 2.0 - 1.0); o.xz = turn * o.xz; o.xy = turn * o.xy;
      if (nl > 0.0) direct += bangSees(i, to + o * (0.012 + 0.006 * l)); around += bangSees(i, to - o * (0.25 + 0.16 * l) * (0.5 + 0.5 * fract(dice + float(k) * 0.618)));
    }
    sum += uBang[i].w * (max(nl, 0.0) * direct * 0.25 / (0.8 + l * l) + (0.6 + 0.4 * nl) * around * 0.25 * 0.09 / (5.0 + l * l));
  }
  return vec3(1.0, 0.985, 0.95) * sum;
}
#endif
/** Fires, shots and flashbangs together, for whatever is not a surface of the map. */
vec3 nearLight(vec3 p, vec3 n) {
  #ifdef WEATHER
    return fireLight(p, n) + bangLight(p, n);
  #else
    return fireLight(p, n);
  #endif
}

vec3 skyLight(vec3 n) { return dimmed(mix(uSkyDown, uSkyUp, n.y * 0.5 + 0.5)); }

float specD(float a, float nh) { float a2 = a * a, d = nh * nh * (a2 - 1.0) + 1.0; return a2 / (3.14159 * d * d); }

#ifdef MOVING
/** Shadows of players and weapons: near the camera, further away, and those of the hands on themselves; and how dark corners are. */
uniform mat4 uMoving[3]; uniform vec4 uCorner; uniform highp sampler2DArrayShadow tMoving; uniform highp sampler2D tShade, tDistance;
uniform highp sampler2DArray tBlocks;
/** The sun is a disc: the further away what keeps its light off, the softer the border of the shadow. Only for the pictures from the sun that the map itself is in. */
float disc(vec3 p, vec3 n, int i) {
  float wide = i == 0 ? 15.0 : 68.0, px = wide / float(textureSize(tBlocks, 0).x), slope = 1.0 - max(dot(n, uSunDir), 0.0); vec3 c = (uMoving[i] * vec4(p + n * px * (1.6 + 2.5 * slope), 1.0)).xyz * 0.5 + 0.5;
  if (any(lessThan(c, vec3(0.012))) || any(greaterThan(c, vec3(0.988)))) return -1.0;
  float turn = 6.2832 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))), far = 0.0, count = 0.0, look = 0.11 / wide, high = 120.0;
  for (int k = 0; k < 12; k++) { float a = turn + float(k) * 2.39996; float z = texture(tBlocks, vec3(c.xy + vec2(cos(a), sin(a)) * look * sqrt((float(k) + 0.5) / 12.0), float(i))).r; if (z < c.z - 0.00004) { far += z; count += 1.0; } }
  if (count == 0.0) return 1.0;
  float soft = clamp((c.z - far / count) * high * 0.0075, px * 0.9, 0.11) / wide, r = 0.0;
  for (int k = 0; k < 20; k++) { float a = turn + float(k) * 2.39996; r += texture(tMoving, vec4(c.xy + vec2(cos(a), sin(a)) * soft * sqrt((float(k) + 0.5) / 20.0), float(i), c.z)); }
  return r / 20.0;
}
float casts(vec3 p, vec3 n, int i, float off, float wide) {
  vec3 c = (uMoving[i] * vec4(p + n * off, 1.0)).xyz * 0.5 + 0.5; if (any(lessThan(c, vec3(0.004))) || any(greaterThan(c, vec3(0.996)))) return -1.0;
  float r = 0.0, px = wide / float(textureSize(tMoving, 0).x);
  if (uFine.x > 0.5) { for (int y = -2; y <= 2; y++) for (int x = -2; x <= 2; x++) r += texture(tMoving, vec4(c.xy + (vec2(x, y) + 0.3 * vec2(y, -x)) * px * 0.9, float(i), c.z)); return r / 25.0; }
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) r += texture(tMoving, vec4(c.xy + (vec2(x, y) + 0.3 * vec2(y, -x)) * px, float(i), c.z));
  return r / 9.0;
}
/** Smoke of grenades keeps the sun off what lies behind it: for every cloud its middle and how strong its shadow is; how much gets through and how deep the shadow begins, seen from the sun. */
uniform vec4 uSmokeAt[4]; uniform highp sampler2DArray tSmokes;
float smokeShade(vec3 p) {
  if (uSmokeAt[0].w <= 0.0) return 1.0;
  vec3 u = normalize(cross(vec3(0.0, 1.0, 0.0), uSunDir)), v = cross(uSunDir, u); float r = 1.0;
  for (int i = 0; i < 4; i++) {
    if (uSmokeAt[i].w <= 0.0) break; vec3 d = p - uSmokeAt[i].xyz; vec2 c = vec2(dot(d, u), dot(d, v)) / 16.0 + 0.5; float deep = -dot(d, uSunDir); if (deep < -8.0 || any(lessThan(c, vec2(0.0))) || any(greaterThan(c, vec2(1.0)))) continue;
    vec2 s = texture(tSmokes, vec3(c, float(i))).rg; r *= mix(1.0, s.r, smoothstep(s.g, s.g + 1.6, deep) * uSmokeAt[i].w);
  }
  return r;
}
float movingShadow(vec3 p, vec3 n) {
  if (uCorner.w <= 0.0) return 1.0;
  float s = -1.0;
  #ifdef VIEW
    s = casts(p, n, 2, 0.0022, 1.5); return s < 0.0 ? 1.0 : s;
  #else
    s = casts(p, n, 0, 0.012, 1.3); if (s < 0.0) s = casts(p, n, 1, 0.05, 1.1); return s < 0.0 ? 1.0 : s;
  #endif
}
/** What stands close by between a spot and the sun, found by following the way there over the picture: the small shadows that no map of shadows is fine enough for. */
float touching(vec3 p, vec3 n) {
  if (uFine.x < 0.5 || uCorner.z <= 0.0) return 1.0;
  float near = 1.0 / gl_FragCoord.w, dice = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))), reach = 0.16 + 0.012 * near; if (near > 45.0) return 1.0; mat4 m = projectionMatrix * viewMatrix;
  // On ground seen at a flat angle one point of the picture covers a long stretch: only what stands out from that is a shadow.
  float flat_ = near * near * 2.0 / (float(textureSize(tDistance, 0).y) * projectionMatrix[1][1]) / max(abs(dot(n, cameraPosition - p)), 0.02), low = 0.008 + 0.0016 * near + 0.75 * flat_;
  for (int i = 0; i < 12; i++) {
    vec4 q = m * vec4(p + n * (0.006 + 0.0012 * near) + uSunDir * reach * (float(i) + dice) / 12.0, 1.0); vec2 uv = q.xy / q.w * 0.5 + 0.5; if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) break;
    float z = textureLod(tDistance, uv, 0.0).r, d = q.w - z; if (z > 0.0 && d > low && d < 0.14 + 0.01 * near) return mix(0.12 + 0.55 * float(i) / 12.0, 1.0, smoothstep(25.0, 45.0, near));
  }
  return 1.0;
}
/** Light of fires and shots, with the shadows of whatever stands between. */
float between(vec3 p, vec3 to, float l) {
  float dice = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))); mat4 m = projectionMatrix * viewMatrix;
  for (int i = 0; i < 14; i++) { float t = (float(i) + 0.4 + dice) / 15.5; vec4 q = m * vec4(p + to * (0.03 + (l - 0.25) * t), 1.0); if (q.w < 0.05) break; vec2 uv = q.xy / q.w * 0.5 + 0.5; if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) break; float z = textureLod(tDistance, uv, 0.0).r, d = q.w - z; if (z > 0.0 && d > 0.05 && d < 0.7) return 0.22; }
  return 1.0;
}
vec3 fireLit(vec3 p, vec3 n) {
  #ifdef VIEW
    return fireLight(p, n);
  #else
  if (uFine.x < 0.5 || uCorner.z <= 0.0) return fireLight(p, n);
  vec3 f = vec3(0.0);
  for (int i = 0; i < 4; i++) { if (uFires[i].w <= 0.0) continue; vec3 d = uFires[i].xyz + vec3(0.0, 0.45, 0.0) - p; float l = length(d), e = clamp(1.0 - pow(l / 9.0, 4.0), 0.0, 1.0); if (e <= 0.0) continue; d /= max(l, 0.05); f += vec3(1.0, 0.66, 0.29) * 1.15 * uFires[i].w * (max(dot(n, d), 0.0) * 0.85 + 0.15) * e * e / (0.35 + l * l * 0.55) * (l > 0.5 ? between(p + n * 0.02, d, l) : 1.0); }
  for (int i = 0; i < 3; i++) { if (uFlash[i].w <= 0.0) break; vec3 d = uFlash[i].xyz - p; float l = length(d), e = clamp(1.0 - pow(l / 11.0, 4.0), 0.0, 1.0); if (e <= 0.0) continue; d /= max(l, 0.05); f += flashTone(uFlash[i].w) * (max(dot(n, d), 0.0) * 0.85 + 0.15) * e * e / (0.25 + l * l * 0.7) * (l > 0.5 ? between(p + n * 0.02, d, l) : 1.0); }
  return f;
  #endif
}
/** What a lamp gives to a surface, with its shine. */
vec3 lampLit(vec3 p, vec3 n, vec3 v, vec3 albedo, float rough, float metal, float ao) {
  vec3 sum = vec3(0.0); int count = int(uFine.z); if (count == 0) return sum; float a = max(rough * rough, 0.02); vec3 f0 = mix(vec3(0.04), albedo, metal);
  for (int i = 0; i < count; i++) {
    vec3 d = uLampAt[i].xyz - p; float l = length(d); if (l > uLampAt[i].w) continue; d /= max(l, 0.02); float nl = dot(n, d); if (nl <= 0.0) continue; float e = lampFalls(i, d, l); if (e < 0.002) continue;
    float s = lampSees(i, p + n * (0.02 + 0.012 * l)); if (s <= 0.0) continue;
    #ifndef VIEW
      if (uCorner.z > 0.0 && e * uLampColor[i].a > 0.02) s *= between(p + n * 0.02, d, l);
    #endif
    vec3 h = normalize(v + d); vec3 f = f0 + (1.0 - f0) * pow(1.0 - max(dot(v, h), 0.0), 5.0); float nv = max(dot(n, v), 1e-3), k = a * 0.5;
    sum += uLampColor[i].rgb * e * s * nl * (albedo * (1.0 - metal) * mix(1.0, ao, 0.6) + f * min(specD(a, max(dot(n, h), 0.0)) / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k) * 4.0), 30.0));
  }
  return sum;
}
float corner() {
  if (uCorner.z <= 0.0) return 1.0;
  // Worked out at half size: of the four values around this pixel those at its own distance count.
  vec2 uv = gl_FragCoord.xy * uCorner.xy, f = fract(uv * vec2(textureSize(tShade, 0)) - 0.5); vec4 a = textureGather(tShade, uv, 0), z = textureGather(tShade, uv, 1); float here = 1.0 / gl_FragCoord.w;
  vec4 w = vec4((1.0 - f.x) * f.y, f.x * f.y, f.x * (1.0 - f.y), (1.0 - f.x) * (1.0 - f.y)) + 0.02; w /= 0.03 + abs(z - here) / here; return dot(a, w) / dot(w, vec4(1.0));
}
#endif

#ifdef MOVING
#define burning fireLit
#else
#define burning fireLight
#endif
float glossy = 1.0; // how much of a mirror a surface is; whatever lays reflections over the finished picture reads it
vec2 shine = vec2(1.0); // how much of the sun's highlight and of the surroundings a material gives back
vec3 shade(vec3 world, vec3 albedo, vec3 n, vec3 v, float rough, float metal, vec3 ambient, float sun, float ao, int volume) {
  #ifdef MOVING
    if (sun > 0.0 && dot(n, uSunDir) > 0.0) {
      #ifndef VIEW
        float whole = -1.0; if (uFine.w > 0.0 && uCorner.w > 0.0) { vec3 g = normalize(cross(dFdx(world), dFdy(world))); g *= sign(dot(g, v)); whole = disc(world, g, 0); if (whole < 0.0) whole = disc(world, g, 1); }
        sun = (whole >= 0.0 ? smoothstep(0.0, 0.3, sun) * whole : sun * movingShadow(world, n)) * smokeShade(world);
      #else
        sun *= movingShadow(world, n) * smokeShade(world);
      #endif
      #ifndef VIEW
        if (sun > 0.02) sun *= touching(world, n);
      #endif
    }
    ao *= corner();
    // Shade under an open sky is blue, and dark corners take on the colour of what closes them in.
    if (uFine.w > 0.0) { float y = dot(ambient, vec3(0.2126, 0.7152, 0.0722)); ambient = mix(ambient, vec3(0.80, 0.95, 1.30) * y, 0.3 * smoothstep(1.35, 0.85, ambient.b / max(ambient.r, 1e-4))); float g = dot(albedo, vec3(0.333)); ao = max(ao, ((ao * (2.04 * g - 0.33) - (4.8 * g - 0.64)) * ao + (2.76 * g + 0.69)) * ao); }
  #endif
  float nl = max(dot(n, uSunDir), 0.0) * sun;
  vec3 f0 = mix(vec3(0.04), albedo, metal), h = normalize(v + uSunDir);
  // Where the surface curves within a pixel its highlight is spread out, or it would sparkle.
  #ifndef IN_VERTEX
    vec3 bx = dFdx(n), by = dFdy(n); rough = max(rough, min(pow(clamp(max(dot(bx, bx), dot(by, by)), 0.0, 1.0), 0.333), 0.7));
  #endif
  float a = max(rough * rough, 0.02), nv = max(dot(n, v), 1e-3), nh = max(dot(n, h), 0.0), k = a * 0.5;
  vec3 f = f0 + (1.0 - f0) * pow(1.0 - max(dot(v, h), 0.0), 5.0);
  float g = 1.0 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k) * 4.0);
  vec3 spec = f * min(specD(a, nh) * g, 40.0) * nl;
  vec3 r = reflect(-v, n), env;
  if (volume >= 0 && uCubes.y > 0.0) env = reflection(world, r, n, rough, ambient, volume);
  else env = skyColor(r, rough * 6.0) * min(dot(ambient, vec3(0.333)) / max(dot(uSkyUp, vec3(0.333)), 1e-3), 1.0);
  #ifdef WEATHER
    if (skyish > 0.0) env = mix(env, skyColor(r, 4.0), skyish * smoothstep(0.02, 0.4, r.y) * 0.8);
  #endif
  // How much of the surroundings a surface gives back at this angle.
  vec4 k0 = rough * vec4(-1.0, -0.0275, -0.572, 0.022) + vec4(1.0, 0.0425, 1.04, -0.04); float k1 = min(k0.x * k0.x, exp2(-9.28 * nv)) * k0.x + k0.y;
  vec3 back = f0 * (-1.04 * k1 + k0.z) + 1.04 * k1 + k0.w;
  #ifdef MOVING
    if (uFine.x > 0.5) glossy = clamp(1.0 - rough * 1.7, 0.0, 1.0) * min(dot(back, vec3(0.333)) * ao, 0.75) * smoothstep(0.0, 0.2, ao);
  #endif
  vec3 lamps = vec3(0.0);
  #ifdef MOVING
    lamps = lampLit(world, n, v, albedo, rough, metal, ao);
  #endif
  #ifdef WEATHER
    if (uBang[0].w + uBang[1].w > 0.0) {
      vec3 bang = bangLight(world, n);
      #if defined(MOVING) && !defined(VIEW)
        // Players and whatever else moves stand in the way as far as the picture shows them.
        if (uCorner.z > 0.0) for (int i = 0; i < 2; i++) { vec3 d = uBang[i].xyz - world; float l = length(d); if (uBang[i].w > 0.0 && l > 0.5 && l < 25.0) bang *= mix(between(world + n * 0.02, d / l, l), 1.0, 0.25); }
      #endif
      lamps += (albedo * (1.0 - metal) * mix(1.0, ao, 0.5) + f0 * 0.35) * bang;
    }
  #endif
  return albedo * (1.0 - metal) * (ambient * ao + uSunColor * nl) + spec * uSunColor * shine.x + env * back * ao * shine.y + lamps;
}

/** The two kinds of fog a map can have: one with a colour, one that takes the blurred sky behind the surface. */
vec3 finish(vec3 c, vec3 world) {
  const float INCH = 39.37008;
  vec3 way = world - cameraPosition; float d = length(way) * INCH, z = world.y * INCH;
  if (uHazeColor.a > 0.0) {
    float a = pow(clamp((d - uHaze.x) * uHaze.y, 1e-4, 1.0), uHaze.z) * uHazeColor.a;
    if (uHazeRise.z > 0.0) a *= pow(clamp((z - uHazeRise.x) * uHazeRise.y, 1e-4, 1.0), uHazeRise.z);
    #ifdef ADD
      c *= 1.0 - a;
    #else
      c = mix(c, uHazeColor.rgb, a);
    #endif
  }
  if (uFog.y > 0.0) {
    // Thickest near the ground of the map, gone at the upper height.
    float t = pow(clamp((d - uFog.x) * uFog.y, 0.0, 1.0), uFog.z) * uFogRise.w;
    if (uFogRise.z > 0.0) t *= pow(clamp((z - uFogRise.x) * uFogRise.y, 0.0, 1.0), uFogRise.z);
    #ifdef ADD
      c *= 1.0 - t;
    #else
      if (t > 0.001) c = mix(c, skyColor(normalize(way), clamp(1.0 - t * uFog.w, 0.0, 1.0) * max(log2(float(textureSize(tSky, 0).x)) - 3.0, 0.0)), t);
    #endif
  }
  return min(c, vec3(200.0));
}

#ifdef ENV
uniform sampler2D tOver, tColor3, tNormal3, tHeight3; uniform mat3 uGrade[3]; uniform vec4 uLift[3], uPaint[3], uCurves[3], uShade[3], uHeight[3], uUvs[3], uLayA[2], uLayB[2], uLayC[2], uFacing[2], uBorder[2], uBorderAt[2], uBorderBy[2], uModel, uOverUv; uniform vec3 uSecond, uOverBy, uOverMask, uOver; uniform float uFresh, uRange;
#ifdef WET
  uniform vec4 uWet, uPool, uMud, uRain; uniform float uTime;
#endif
const vec3 LUMA = vec3(0.2125, 0.7154, 0.0721);
float curve(float v, float contrast, float bright) { return clamp(((v - 0.5) * contrast + 0.5) * bright, 0.0, 1.0); }
/** Gives a surface the tint of its model but keeps how bright and dark it is. */
vec3 colorize(vec3 a, vec3 tint, float k) {
  vec3 t = max(tint, 0.001); vec3 n = normalize(t); float l = dot(a, LUMA);
  return clamp(mix(a, n * min(l / dot(n, LUMA), 3.0 * l * max(t.r, max(t.g, t.b))), k), 0.0, 1.0);
}
struct Layer { vec3 color; float ao, height, mask, metal, rough; vec3 normal; };
Layer readLayer(int i, vec4 c, vec4 h, vec3 n) {
  Layer o; vec3 graded = max(uGrade[i] * c.rgb + uLift[i].rgb, 0.0);
  o.mask = curve(h.g, uCurves[i].z, uCurves[i].w); o.height = h.r; o.metal = h.a * uHeight[i].w; o.rough = curve(n.b, uCurves[i].x, uCurves[i].y);
  o.color = mix(uLift[i].w > 0.5 ? graded : c.rgb, graded * uPaint[i].rgb, o.mask);
  o.color = colorize(o.color, vTint, clamp(uModel.a * (1.0 - min(vTint.r, min(vTint.g, vTint.b))), 0.0, 1.0) * o.mask * uHeight[i].z);
  #ifdef MASK
    float shut = i == 0 ? h.b : c.a; // cut-outs keep their outline where others keep the shade
  #else
    float shut = c.a;
  #endif
  o.ao = clamp(mix(uShade[i].x, uShade[i].y, pow(max(shut, 0.0), uShade[i].z)), 0.0, 1.0);
  o.normal = normalize(mix(vec3(0.0, 0.0, 1.0), decodeNormal(n.rg), uShade[i].w));
  return o;
}
vec2 layerUv(int i) { return (uSecond[i] > 0.5 ? vUvs.zw : vUvs.xy) * uUvs[i].xy + uUvs[i].zw; }
/** Where an upper layer shows, from how much of it was painted and from the heights of both. */
float band(float d, float p, float h, float soft, float byHeight) {
  float s = max(soft, 1e-4), q = s * 0.25, e = 0.02 + q, x = clamp(0.5 + d / (2.0 * s), 0.0, 1.0);
  x = max(x, clamp((clamp(p + 0.1 * d + 0.2, 0.0, 1.0) - (0.98 - q)) / e, 0.0, 1.0)) * clamp(clamp(p + 0.05 * d - 0.05, 0.0, 1.0) / e, 0.0, 1.0);
  return clamp(x * mix(0.5, h, byHeight) * 2.0, 0.0, 1.0);
}
/** Puts the upper layer onto what is there: how much each property is replaced or combined is up to the material. */
void lay(inout Layer m, Layer b, int i, float w, float p, float d, float soft, float gate) {
  vec4 A = uLayA[i], B = uLayB[i], C = uLayC[i];
  m.color = mix(m.color, m.color * 2.0 * pow(b.color, vec3(1.0 / 2.2)), w * B.x); m.color = mix(m.color, b.color, clamp(w * A.w, 0.0, 1.0));
  vec3 up = vec3(0.0, 0.0, 1.0), folded = normalize(m.normal + b.normal - up); m.normal = normalize(mix(mix(m.normal, folded, w * B.z), b.normal, w * B.y * gate)); m.normal.z = max(m.normal.z, 0.05); m.height = mix(m.height, b.height, w);
  m.ao = mix(m.ao * mix(1.0, b.ao, w * C.x), b.ao, clamp(w * B.w, 0.0, 1.0)); m.rough = mix(m.rough * (1.0 + (b.rough - m.rough) * 2.0 * w * C.z), b.rough, clamp(w * C.y, 0.0, 1.0)); m.metal = mix(m.metal, b.metal, clamp(w * C.w, 0.0, 1.0)); m.mask = mix(m.mask, b.mask, w);
  if (uBorder[i].a < 0.5) return;
  vec4 at = uBorderAt[i], by = uBorderBy[i]; float seam = clamp(p * 5.0, 0.0, 1.0) * clamp((1.0 - p) * 5.0, 0.0, 1.0), wide = at.y * (0.5 + 0.5 * uHeight[i + 1].x) * seam, s = soft + at.z, k = 0.0, on = by.x > 0.5 ? m.mask : 0.5;
  if (wide > 1e-4) k = (1.0 - smoothstep(wide - s, wide + s, abs(d + at.x))) * (1.0 - clamp(s / wide * 0.01, 0.0, 1.0)) * clamp(seam * mix(4.0, 1.0, clamp(s * 0.5, 0.0, 1.0)), 0.0, 1.0) * mix(clamp(by.y * on * 2.0, 0.0, 1.0), clamp(by.z * on * 2.0, 0.0, 1.0), w);
  vec3 t = uBorder[i].rgb; t = at.w < 0.5 ? m.color * t : at.w < 1.5 ? t : at.w < 2.5 ? m.color * t * 2.0 : colorize(m.color, t, 1.0);
  m.color = mix(m.color, t, k); if (by.w >= 0.0) m.rough = mix(m.rough, by.w, k);
}
/** Seams grow softer with distance, or they would flicker: by the detail left of the height picture. */
float ranged(vec2 uv, sampler2D t, float h, float scale) {
  vec2 s = vec2(textureSize(t, 0)), a = dFdx(uv) * s, b = dFdy(uv) * s; float l = max(0.5 * log2(max(min(dot(a, a), dot(b, b)), 1e-6)), 0.0);
  return l * l * (0.0125 + fwidth(h * scale)) * 0.02 * uRange;
}
/** Older materials: the painted amount lifts the upper layer through the height of the lower one, so that it settles in the gaps first. */
vec2 older(float h1, float z1, float s1, float h2, float z2, float s2, float below, float soft, float p, float byHeight, out float gap) {
  float a = s1 + below, b = s2 + soft, c = s2 - soft, low = (h1 - z1) * a, high = (h2 - z2) * (abs(c) < 1e-4 ? 1e-4 : c) + mix(-z1 * a - (1.0 - z2) * b - soft, (1.0 - z1) * a + z2 * b, p), top = max(low, high), w1 = max(low - top + soft, 0.0), w2 = max(high - top + soft, 0.0);
  gap = high - low; return vec2(clamp(w2 / (w1 + w2 + 1e-4) * mix(0.5, h2, byHeight) * 2.0, 0.0, 1.0), clamp(high + z2 - low, 0.0, 1.0));
}
#ifdef WET
/** Rain that has settled: surfaces grow darker and smoother, and hollows fill with water that mirrors the surroundings. */
void soak(inout Layer m, inout vec3 n, vec3 N) {
  float wp = vLayer.z; if (wp <= 0.0) return;
  float cover = min(wp, 1.0), over = clamp(cover - 0.75, 0.0, 1.0), level = cover + 4.0 * over * over, fade = clamp(level * 20.0, 0.0, 1.0), up = pow(max(N.y, 0.0), uFresh > 0.5 ? uMud.a : 32.0), h = m.height;
  if (uFresh > 0.5) h = (h - uHeight[0].y) * uHeight[0].x * uPool.x + 0.5;
  vec2 q = vWorld.xz; float t = uTime; // small waves, still where the water is shallow
  vec2 ripple = (vec2(cos(q.x * 9.0 + q.y * 4.0 + t * 2.1 + 2.0 * sin(q.y * 3.1 + t * 0.7)), cos(q.y * 8.0 - q.x * 5.0 + t * 1.7 + 2.0 * sin(q.x * 2.7 - t * 0.9))) * 0.012 + vec2(cos(q.x * 23.0 - q.y * 11.0 + t * 3.0), cos(q.y * 21.0 + q.x * 13.0 - t * 2.6)) * 0.006) * cover * uRain.y * up;
  float sheen = clamp(2.0 * level - 0.25 - h * 0.5 + 0.25, 0.0, 1.0), puddle, edge, wet, mud; vec3 water = vec3(ripple.x, 1.0, ripple.y);
  if (uFresh > 0.5) {
    float deep = cover - h - 0.65 + uRain.z; puddle = clamp(deep / max(uWet.z, 1e-4) + 0.5, 0.0, 1.0) * up * fade; edge = clamp((deep + uPool.z) / max(uRain.w, 1e-4) + 0.5, 0.0, 1.0) * uPool.w;
    wet = max(max(sheen * uWet.x * fade, puddle), edge); mud = puddle * clamp(deep * puddle * uPool.y * 12.0, 0.0, 1.0);
    m.color = mix(m.color, pow(m.color, vec3(1.3)) * 0.8, clamp(pow(m.color, vec3(0.25)) * wet * m.rough * 8.0, 0.0, 1.0) * uRain.x); m.color = mix(m.color * mix(1.0, m.ao, puddle), uMud.rgb, mud);
    m.rough = mix(m.rough, uWet.w, max(puddle, (1.0 - m.rough * m.rough) * wet)); m.ao = mix(m.ao, 1.0, puddle); n = normalize(mix(n, normalize(water), puddle));
  } else {
    if (uRain.x > 0.5) h = max(0.0, (h + 0.5 - uHeight[0].y) * uHeight[0].x);
    float rim = level - uPool.z, stand = uMud.a > 0.5 ? max(0.0, rim) : max(0.0, level * up - uPool.z), soft = max(0.001, uWet.z), low = rim - 0.2 * level;
    if (uMud.a > 0.5) water = N + vec3(ripple.x, 0.0, ripple.y);
    puddle = (1.0 - smoothstep(stand - vLayer.w - 2.0 * soft, stand + soft, h)) * fade; edge = max((1.0 - smoothstep(min(low, cover - 1e-3), cover, h)) * uPool.w * fade, puddle) * uWet.y;
    float deep = cover - 1.0 - h; mud = clamp(deep + 2.0 * uPool.x - 1.0, 0.0, 1.0) * uPool.y * puddle; wet = max(clamp(sheen * uWet.x * fade + puddle, 0.0, 1.0), edge);
    vec3 dark = mix(m.color, pow(m.color, vec3(1.3)) * 0.8, clamp(pow(m.color, vec3(0.25)) * wet * m.rough * 8.0, 0.0, 1.0));
    m.color = mix(mix(dark, dark * 0.5, clamp(puddle * 1.5, 0.0, 1.0)) * mix(1.0, m.ao, edge) * mix(1.0, 1.0 - deep, mud), uMud.rgb, edge * mud);
    m.rough = mix(m.rough, uWet.w, wet); m.ao = mix(m.ao, 1.0, edge); n = normalize(mix(n, normalize(water), clamp(puddle * uWet.y * 4.0, 0.0, 1.0)));
  }
}
#endif
/** Moss and dust settle on what faces up. */
float settle(vec4 f, vec3 N) { return f.x < 0.5 ? 1.0 : smoothstep(1.0 - f.y - f.z * f.y, 1.0 - f.y + f.z * f.y, N.y * 0.5 + 0.5); }
#endif
#if defined(MOVING) && defined(DEEP)
/** Stones, bricks and planks get real depth at the finest quality: the line of sight is followed into the heights of a material, which can be a mix of two. Returns how far the spot that is seen lies from here, in steps over the screen: any set of coordinates can follow it. */
vec2 sink(sampler2D ta, vec2 ua, sampler2D tb, vec2 ub, float share, float most) {
  if (uFine.x < 0.5) return vec2(0.0);
  vec3 dx = dFdx(vWorld), dy = dFdy(vWorld), way = vWorld - cameraPosition, up = normalize(vNormal); float far = length(way); way /= far; float down = abs(dot(way, up)); if (far > 16.0 || down < 0.1) return vec2(0.0);
  vec2 ax = dFdx(ua) * 1.6, ay = dFdy(ua) * 1.6, bx = dFdx(ub) * 1.6, by = dFdy(ub) * 1.6; vec3 along = (way - up * dot(way, up)) / down; float a = dot(dx, dx), b = dot(dx, dy), d = dot(dy, dy), e = dot(dx, along), f = dot(dy, along), det = a * d - b * b;
  vec2 k = vec2(d * e - b * f, a * f - b * e) / max(det, 1e-14) * most * uFine.y * smoothstep(16.0, 9.0, far) * smoothstep(0.1, 0.3, down) / 1.6, sa = ax * k.x + ay * k.y, sb = bx * k.x + by * k.y; float t = 0.0, was = 0.0, past = 0.0, now = 0.0; const float STEPS = 28.0;
  for (float i = 0.0; i < STEPS; i++) { float deep = 1.0 - textureGrad(ta, ua + sa * t, ax, ay).r; if (share > 0.0) deep = mix(deep, 1.0 - textureGrad(tb, ub + sb * t, bx, by).r, share); now = deep - t; if (now <= 0.0) break; past = now; was = t; t += 1.0 / STEPS; }
  return k * 1.6 * (was + (t - was) * past / max(past - now, 1e-4));
}
#endif
void main() {
  #ifdef STREWN
    if (vFade < 1.0 && fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) >= vFade) discard;
  #endif
  vec4 c = texture(tColor, vUv, -0.5); // a little sharper than the hardware would choose
  #ifdef BEAM
  {
    // Shafts of light and drifting dust: three moving masks, faint from the side and up close.
    float a = c.a * vColor.a * uOpacity;
    a *= texture(tNormal, vUvs.xy * uMasks[0].xy + uMasks[0].zw * uTime).r * texture(tAo, vUvs.xy * uMasks[1].xy + uMasks[1].zw * uTime).r * texture(tMetal, vUvs.xy * uMasks[2].xy + uMasks[2].zw * uTime).r;
    vec3 ray = vWorld - cameraPosition; float f = abs(dot(normalize(ray), normalize(vNormal)));
    a *= mix(uFace.z, uFace.w, clamp(pow(f, uFace.x) * uFace.y, 0.0, 1.0));
    if (uFade.x > 0.0) a *= pow(mix(uFade.z, uFade.w, clamp(length(ray) * 39.37 / uFade.x, 0.0, 1.0)), uFade.y);
    vec3 b = dimmed(c.rgb * vColor.rgb * vTint * uBoost);
    #ifdef WEATHER
      b *= 1.0 - uLit.a; // no shafts of light without a sun
    #endif
    #ifdef ADD
      outColor = vec4(finish(b * a, vWorld), 1.0);
    #else
      outColor = vec4(finish(b, vWorld), clamp(a, 0.0, 1.0));
    #endif
    return;
  }
  #endif
  #ifdef WATER
  {
    vec3 N = normalize(vNormal), v = normalize(cameraPosition - vWorld); vec2 q = vWorld.xz * 0.35;
    vec2 a = texture(tNormal, q + uTime * vec2(0.02, 0.013)).rg + texture(tNormal, q * 1.7 - uTime * vec2(0.016, 0.021)).rg - 1.0;
    vec3 n = normalize(N + vec3(a.x, 0.0, a.y) * 0.08); int volume = volumeAt(vWorld + N * 0.35);
    vec3 light = volume >= 0 && uProbeSize.w > 0.0 ? probeLight(vWorld, N, volume) : skyLight(N);
    float f = 0.02 + 0.98 * pow(1.0 - max(dot(n, v), 0.0), 5.0), sun = sunShadow(vWorld, N);
    vec3 r = reflect(-v, n), env = volume >= 0 && uCubes.y > 0.0 ? reflection(vWorld, r, n, 0.05, light, volume) : skyColor(r, 0.0);
    outColor = vec4(finish(uWater * (light + uSunColor * sun * max(uSunDir.y, 0.0)) * (1.0 - f) + env * f + uSunColor * sun * pow(max(dot(r, uSunDir), 0.0), 900.0) * 12.0, vWorld), mix(0.78, 1.0, f));
    return;
  }
  #endif
  #ifdef GLASS
  {
    // Dust on the pane, its own colour, and what it mirrors. Blended so that the pane tints what lies behind it.
    vec3 nr = texture(tNormal, vUv).rgb, N = normalize(vNormal), v = normalize(cameraPosition - vWorld), ts = decodeNormal(nr.rg); if (!gl_FrontFacing) N = -N;
    vec3 n = normalize(vTangent * ts.x + vBitangent * ts.y + N * ts.z); vec4 g = texture(tTint, vUv); int volume = volumeAt(vWorld + N * 0.35);
    float dust = mix(uClear.x, uClear.y, clamp(c.a * vColor.a, 0.0, 1.0)), nv = clamp(dot(n, v), 0.0, 1.0), f = 0.04 + 0.96 * pow(1.0 - nv, 5.0), rough = clamp(nr.b * vColor.a, 0.02, 1.0), sun;
    vec3 ambient;
    #ifdef LIT
      ambient = dimmed(texture(tLight, vLight).rgb); sun = 1.0 - texture(tLightSun, vLight).r;
    #else
      sun = sunShadow(vWorld, N); ambient = volume >= 0 && uProbeSize.w > 0.0 ? probeLight(vWorld, n, volume) : skyLight(n) * mix(0.55, 1.0, sun);
    #endif
    vec3 r = reflect(-v, n), env = volume >= 0 && uCubes.y > 0.0 ? reflection(vWorld, r, n, rough, ambient, volume) : skyColor(r, rough * 6.0), h = normalize(v + uSunDir);
    vec3 lit = c.rgb * vTint * (ambient + uSunColor * abs(dot(n, uSunDir)) * sun) * dust + env * f + uSunColor * sun * f * min(specD(max(rough * rough, 0.02), max(dot(n, h), 0.0)), 40.0) * 0.25;
    vec3 through = pow(max(g.rgb * vColor.rgb * vTint, 0.001), vec3(1.0 / max(0.01, sqrt(1.0 - (1.0 - nv * nv) / 2.25)))) * (1.0 - f) * (1.0 - dust);
    outColor = vec4(finish(lit, vWorld), 1.0 - dot(through, vec3(0.333)));
    return;
  }
  #endif
  #ifdef ENV
  {
    vec2 uv0 = layerUv(0), uv1 = layerUv(1);
    #if defined(MOVING) && defined(DEEP)
    { // only what has several layers: things made of one piece have pictures whose parts do not belong next to each other
      vec2 k = sink(tTint, uv0, tBlend, uv1, clamp(vLayer.x * 1.1 - 0.05, 0.0, 1.0), 0.03);
      vec2 a = dFdx(uv0) * k.x + dFdy(uv0) * k.y, b = dFdx(uv1) * k.x + dFdy(uv1) * k.y; uv0 += a; uv1 += b;
    }
    #endif
    vec4 h = texture(tTint, uv0); c = texture(tColor, uv0, -0.5);
    #ifdef MASK
      if (c.a < uCut) discard;
    #endif
    Layer m = readLayer(0, c, h, texture(tNormal, uv0).rgb); vec3 masks = vec3(m.mask), share = vec3(1.0, 0.0, 0.0);
    #ifdef ENV2
      vec3 Nw = normalize(vNormal); Layer b = readLayer(1, texture(tColor2, uv1, -0.5), texture(tBlend, uv1), texture(tNormal2, uv1).rgb); masks.y = b.mask; float h1 = m.height, h2 = b.height;
      float p = clamp(vLayer.x * 1.1 - 0.05, 0.0, 1.0) * settle(uFacing[0], Nw), r1 = ranged(uv0, tTint, h1, uHeight[0].x), r2 = ranged(uv1, tBlend, h2, uHeight[1].x), base2 = clamp(vLayer.w + uLayA[0].x, 1e-4, 1.0), z1 = uHeight[0].y, z2 = uHeight[1].y, w, d, gate = 1.0;
      float p3 = 0.0;
      #ifdef ENV3
        p3 = clamp(vLayer.y * 1.1 - 0.05, 0.0, 1.0) * settle(uFacing[1], Nw);
      #endif
      vec3 parts = vec3(clamp(1.0 - p - p3, 0.0, 1.0), p, p3); parts /= max(length(parts), 1e-3); r1 *= parts.x; r2 *= parts.y; float soft = base2 + r1 * 2.0 + r2;
      float under = (m.height - z1) * uHeight[0].x, raw = 0.0;
      if (uFresh > 0.5) {
        float sg = 2.0 * p - 1.0, top = (b.height - z2) * uHeight[1].x + sg; d = top - under * uLayA[0].y; w = band(d, p, b.height, soft, uLayA[0].z);
        under = mix(under, top, w); raw = max(sg, 0.0) * w;
      } else {
        vec2 o = older(h1, z1 + r1 * 0.5, uHeight[0].x, h2, z2 + (r1 + r2) * 0.5, uHeight[1].x, base2 + r1, soft, p, uLayA[0].z, d); w = o.x; gate = o.y;
      }
      lay(m, b, 0, w, p, d, soft, gate); share = vec3(1.0 - w, w, 0.0);
      #ifdef ENV3
        vec2 uv2 = layerUv(2);
        #ifdef NORMAL3
          vec3 n3 = texture(tNormal3, uv2).rgb;
        #else
          vec3 n3 = vec3(0.502, 0.502, 0.8);
        #endif
        Layer q = readLayer(2, texture(tColor3, uv2, -0.5), texture(tHeight3, uv2), n3); masks.z = q.mask;
        float r3 = ranged(uv2, tHeight3, q.height, uHeight[2].x) * parts.z, soft3 = clamp(vLayer.w + uLayA[1].x, 1e-4, 1.0) + r1 + r2 + r3, d3, w3, gate3 = 1.0;
        if (uFresh > 0.5) { d3 = (q.height - uHeight[2].y) * uHeight[2].x + 2.0 * p3 - 1.0 + raw - mix(raw, under, uLayA[1].y); w3 = band(d3, p3, q.height, soft3, uLayA[1].z); }
        else { vec2 o = older(mix(h1, h2, w), mix(z1, z2, w), mix(uHeight[0].x, uHeight[1].x, w), q.height, uHeight[2].y + (r1 + r2 + r3) * 0.5, uHeight[2].x, soft3 - r3, soft3, p3, uLayA[1].z, d3); w3 = o.x; gate3 = o.y; }
        lay(m, q, 1, w3, p3, d3, soft3, gate3); share = vec3(share.xy * (1.0 - w3), w3);
      #endif
    #endif
    #ifdef PAINT
      vec3 vp = vec3(uPaint[0].w, uPaint[1].w, uPaint[2].w), pk = mix(mix(masks, vec3(1.0), step(0.5, vp)), vec3(0.0), step(1.5, vp));
      m.color *= mix(vec3(1.0), mix(vec3(1.0), vColor.rgb, vColor.a), clamp(dot(pk, share), 0.0, 1.0));
    #endif
    #ifdef OVER
      vec3 o = texture(tOver, (uOver.z > 0.5 ? vUvs.zw : vUvs.xy) * uOverUv.xy + uOverUv.zw).rgb * 2.0 - 1.0;
      o = max(1.0 + (1.0 - pow(1.0 - max(o, 0.0), vec3(uOver.x))) * uOver.x + (pow(1.0 + min(o, 0.0), vec3(uOver.y)) - 1.0) * uOver.y, 0.0);
      m.color *= mix(vec3(1.0), o, clamp(dot(mix(vec3(1.0), mix(masks, 1.0 - masks, step(uOverMask, vec3(-1e-4))), abs(uOverMask)) * uOverBy, share), 0.0, 1.0));
    #endif
    vec3 N = normalize(vNormal);
    #ifdef TWO_SIDED
      if (!gl_FrontFacing) N = -N;
    #endif
    vec3 n = normalize(vTangent * m.normal.x + vBitangent * m.normal.y + N * m.normal.z), v = normalize(cameraPosition - vWorld), ambient; float sun; int volume = volumeAt(vWorld + N * 0.35);
    #ifdef WET
      soak(m, n, N);
    #endif
    #ifdef LIT
      vec3 irr = dimmed(texture(tLight, vLight).rgb), dl = texture(tLightDir, vLight).rgb; vec2 dxy = dl.xy * 2.0 - 1.0; float dz = sqrt(max(1.0 - dot(dxy, dxy), 0.0)); vec3 even = irr * dl.z;
      ambient = max(dot(vec3(dxy, dz), m.normal), 0.0) * (irr - even) / max(dz, 0.05) + even; sun = 1.0 - texture(tLightSun, vLight).r;
    #else
      sun = sunShadow(vWorld, N); ambient = volume >= 0 && uProbeSize.w > 0.0 ? probeLight(vWorld, n, volume) : skyLight(n) * mix(0.55, 1.0, sun);
    #endif
    #ifdef WEATHER
      if (uSoak.x + uSoak.z > 0.0) weathered(m.color, n, m.rough, m.metal, m.ao, N, vWorld, 1.0, uTime);
    #endif
    outColor = vec4(finish(shade(vWorld, m.color, n, v, clamp(m.rough, 0.04, 1.0), m.metal, ambient + burning(vWorld, n), sun, m.ao, volume), vWorld), glossy);
    return;
  }
  #endif
  #ifdef PAINT
    c *= vec4(vColor.rgb, vColor.a);
  #endif
  #ifdef MASK
    if (c.a < uCut) discard;
  #endif
  #ifdef MOD2X
    #ifdef FILM
      // A strip of pictures played one after the other.
      float at = mod(floor(uTime / uFilm.w), uFilm.z); c = textureGrad(tColor, (fract(vUv) + vec2(mod(at, uFilm.x), floor(at / uFilm.x))) / uFilm.xy, dFdx(vUv) / uFilm.xy, dFdy(vUv) / uFilm.xy);
    #endif
    outColor = vec4(mix(vec3(0.5), pow(c.rgb * vTint, vec3(1.0 / 2.2)), c.a * uOpacity), 1.0);
    return;
  #endif
  c.a *= uOpacity;
  #ifdef DETAIL
    float dk = uDetail.x;
    #ifdef DETAIL_MASK
      dk *= texture(tDetailMask, vUv).r;
    #endif
    c.rgb *= mix(vec3(1.0), texture(tDetail, (uDetail.y > 0.5 ? vUvs.zw : vUvs.xy) * uDetailUv.xy + uDetailUv.zw).rgb * 2.0, dk);
  #endif
  #ifdef DECAL
    {
      vec4 q = texture(tDecal, vUvs.zw); q.rgb = pow(q.rgb, vec3(2.2));
      #ifdef DECAL_OVER
        c.rgb = mix(c.rgb, q.rgb, q.a);
      #else
        c.rgb *= mix(vec3(1.0), q.rgb, q.a);
      #endif
    }
  #endif
  vec3 shining = vec3(0.0);
  #ifdef BEHIND
    {
      vec3 q = texture(tNormal, vUv).rgb, t = decodeNormal(q.rg), v = normalize(cameraPosition - vWorld), g = normalize(vNormal); float nv = clamp(dot(v, g), 1e-4, 1.0); vec2 slide = -vec2(dot(v, vTangent), dot(v, vBitangent)) * -pow(nv, 0.7) / nv, bend = vec2(t.x, -t.y);
      vec4 a = texture(tColor2, vUv + bend * uBehind[0].y + slide * uBehind[0].x / 1024.0, mix(uBehind[0].z, uBehind[0].w, q.b)); vec3 b = texture(tDeep, vUv + bend * uBehind[1].y + slide * uBehind[1].x / 1024.0, mix(uBehind[1].z, uBehind[1].w, q.b)).rgb;
      float mask = texture(tBlend, vUv).r;
      #ifdef SHINING
        vec3 out_ = b;
        #ifdef AROUND
          out_ *= textureLod(tAround, -v.zxy + vec3(bend * uBehind[1].y, 0.0), mix(uBehind[1].z, uBehind[1].w, q.b)).rgb;
        #endif
        shining = mix(out_ * uShining[1].rgb * clamp(pow(nv, uShining[1].w), 0.0, 1.0), a.rgb * uShining[0].rgb, a.a) * (1.0 - mask) * vTint;
      #endif
      c.rgb = mix(mix(b, a.rgb, a.a), c.rgb, mask);
    }
  #endif
  vec3 tint = vTint;
  #ifdef TINTMASK
    tint = mix(vec3(1.0), tint, texture(tTint, vUv).r);
  #endif
  #ifdef UNLIT
    outColor = vec4(finish(c.rgb * tint, vWorld), c.a);
  #else
    vec3 nr = texture(tNormal, vUv).rgb;
    float ao = texture(tAo, vUv).r;
    #ifdef LAYERS
      c.rgb *= uTint1;
      vec2 uv2 = vUv * uSeam.xy; vec4 m = texture(tBlend, uv2); float w = vLayer.r;
      #if SEAM > 0
        #if SEAM == 1
          float soft = m.r, mid = m.g;
        #elif SEAM == 3
          float soft = uSoft, mid = m.a;
        #elif SEAM == 4
          float soft = max(vLayer.a, 0.1), mid = m.r;
        #else
          float soft = uSoft, mid = m.g;
        #endif
        soft = max(soft, 0.004); w = smoothstep(max(0.0, mid - soft), min(1.0, mid + soft), w);
      #endif
      vec3 upper = texture(tColor2, uv2).rgb * uTint2;
      #if SEAM == 4
        c.rgb *= tint; upper *= mix(vec3(1.0), vTint, uSeam.z); tint = vec3(1.0);
      #endif
      c.rgb = mix(c.rgb, upper, w);
      nr = mix(nr, texture(tNormal2, uv2).rgb, w);
    #endif
    vec3 ts = decodeNormal(nr.rg);
    #if defined(MOVING) && !defined(LAYERS) && !defined(TWO_SIDED)
      // Close by, what is dark in the picture of a surface lies a little deeper: pores, cracks and grains that no normal map has room for.
      if (uFine.w > 0.0) {
        float close = smoothstep(9.0, 2.0, distance(vWorld, cameraPosition)); ts.xy *= 1.0 + 0.35 * uFine.w;
        if (close > 0.0) { vec2 px = 1.0 / vec2(textureSize(tColor, 0)); const vec3 Y = vec3(0.3, 0.6, 0.1); float h = dot(texture(tColor, vUv).rgb, Y), u = dot(texture(tColor, vUv + vec2(px.x, 0.0)).rgb, Y), w = dot(texture(tColor, vUv + vec2(0.0, px.y)).rgb, Y); ts.xy += clamp(vec2(h - u, h - w) / (h + 0.08) * 0.8, -0.45, 0.45) * close; }
        ts = normalize(ts);
      }
    #endif
    vec3 N = normalize(vNormal);
    #ifdef TWO_SIDED
      if (!gl_FrontFacing) N = -N;
    #endif
    vec3 n = normalize(vTangent * ts.x + vBitangent * ts.y + N * ts.z);
    vec3 v = normalize(cameraPosition - vWorld);
    #ifdef METAL_ALPHA
      float metal = c.a;
    #else
      float metal = max(uMetal, texture(tMetal, vUv).g);
    #endif
    vec3 ambient; float sun; int volume = volumeAt(vWorld + N * 0.35);
    #ifdef LIT
      vec3 irr = dimmed(texture(tLight, vLight).rgb);
      vec3 d = texture(tLightDir, vLight).rgb;
      vec2 dxy = d.xy * 2.0 - 1.0;
      float dz = sqrt(max(1.0 - dot(dxy, dxy), 0.0));
      vec3 flat_ = irr * d.z;
      ambient = max(dot(vec3(dxy, dz), ts), 0.0) * (irr - flat_) / max(dz, 0.1) + flat_;
      sun = 1.0 - texture(tLightSun, vLight).r;
    #else
      sun = sunShadow(vWorld, N);
      ambient = volume >= 0 && uProbeSize.w > 0.0 ? probeLight(vWorld, n, volume) : skyLight(n) * mix(0.55, 1.0, sun);
    #endif
    shine = uShine; vec3 paint = c.rgb * tint; float rough = nr.b;
    #ifdef WEATHER
      if (uSoak.x + uSoak.z > 0.0) weathered(paint, n, rough, metal, ao, N, vWorld, 1.0, uTime);
    #endif
    vec3 lit = shade(vWorld, paint, n, v, clamp(rough, 0.04, 1.0), metal, ambient + burning(vWorld, n), sun, ao, volume);
    #ifdef THROUGH
      // Leaves let through some of the light that falls on their other side.
      vec3 behind = volume >= 0 && uProbeSize.w > 0.0 ? probeLight(vWorld, -n, volume) : skyLight(-n) * mix(0.55, 1.0, sun);
      lit += texture(tThrough, vUv).rgb * tint * (behind + uSunColor * sun * max(dot(-n, uSunDir), 0.0)) * ao;
    #endif
    #ifdef GLOW
      lit += uGlow.rgb * texture(tGlow, vUv).rgb * mix(vec3(1.0), c.rgb, uGlow.a);
    #endif
    outColor = vec4(finish(lit + shining, vWorld), c.a);
  #endif
  #ifdef OPAQUE
    outColor.a = glossy;
  #endif
}