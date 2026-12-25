
in vec3 vWorld, vNormal, vTangent, vBitangent; in vec2 vUv; in vec4 vMark; flat in float vProbe;
#ifdef STICKERS
  in vec2 vPlace; uniform vec4 uStick[5], uFinish[5]; uniform vec2 uBias[5]; uniform vec3 uStickTint[5]; uniform sampler2D tStick0, tStick1, tStick2, tStick3, tStick4, tScratch;
#endif
uniform sampler2D tColor, tNormal, tAo, tMetal, tRough; uniform vec3 uTint; uniform float uCut, uRough;
#ifdef FLAME
  uniform vec3 uGlow;
#endif
#ifdef CLEAR
  uniform float uClear;
#endif
#ifdef LIQUID
  uniform vec3 uLiquid; in float vLevel;
#endif
out vec4 outColor;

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

#ifdef WEATHER
in vec3 vRest, vRestN, vAxisX, vAxisY; flat in vec3 vDamp; uniform sampler2D tDrops, tFlows; float gleam = 0.0;
/** Rain on players and weapons, with the game's own pictures of standing drops and of water that runs down. They are laid on from three sides of the model at rest.
    `wet`: how long it has been in the rain; `legs`: how high the water was it waded through; `sky`: one bit for each of the last 24 seconds, set where it stood in the rain, the present one first. */
void beaded(inout vec3 albedo, inout vec3 n, inout float rough, inout float metal, inout float ao, vec3 N, float wet, float legs, uint sky) {
  vec3 rest = normalize(vRestN), w = pow(abs(rest), vec3(5.0)), X = normalize(vAxisX), Y = normalize(vAxisY - X * dot(vAxisY, X)), Z = cross(X, Y), down = -vec3(X.y, Y.y, Z.y), dx = dFdx(vRest), dy = dFdy(vRest); w /= w.x + w.y + w.z; mat3 axes = mat3(X, Y, Z);
  float far = distance(vWorld, cameraPosition), soaked = max(wet, legs), soft = clamp((rough - 0.3) * 1.7, 0.0, 1.0) * (1.0 - metal), top = mix(0.45, 1.0, smoothstep(-0.55, 0.35, N.y)), many = soaked * top * mix(0.85, 0.3, soft); /* cloth drinks most of the drops */ vec3 bend = vec3(0.0); float bead = 0.0, run = 0.0;
  #ifdef VIEW
    const float SIZE = 0.078;
  #else
    const float SIZE = 0.13;
  #endif
  for (int i = 0; i < 3; i++) {
    if (w[i] < 0.06) continue;
    int a = (i + 1) % 3, b = (i + 2) % 3; if (abs(down[a]) > abs(down[b])) { int t = a; a = b; b = t; } float s = down[b] > 0.0 ? 1.0 : -1.0; // b goes downwards
    vec2 q = vec2(vRest[a], vRest[b] * s), qx = vec2(dx[a], dx[b] * s), qy = vec2(dy[a], dy[b] * s); vec3 A = axes[a], B = axes[b] * s;
    for (int k = 0; k < 2; k++) {
      // Every drop has a time of its own at which it falls onto the surface; then it dries, smaller and smaller, until the next one falls. Under a roof none does: only what fell in the rain is there.
      float z = (k == 0 ? 1.0 : 0.57) * SIZE; vec4 d = textureGrad(tDrops, q / z + float(k) * vec2(0.37, 0.71), qx / z, qy / z); float pace = 0.045 + 0.02 * float(k), age = fract(uTime * pace + d.b + float(k) * 0.5); int since = clamp(int(ceil(age / pace - fract(uTime))), 0, 23);
      float fell = legs > 0.01 ? 1.0 : float((sky >> since) & 1u), left = smoothstep(1.0, 0.7, age) * smoothstep(0.0, 0.12, many * 1.06 - fract(d.b * 7.3 + float(k) * 0.31)), there = smoothstep(0.0, 0.02, age) * smoothstep(0.0, 0.25, left) * fell, rim = mix(0.6, 0.1, left);
      float m = smoothstep(rim, rim + 0.14, d.a) * there * w[i] * (1.0 - bead); vec2 t = d.rg * 2.0 - 1.0; bend += (A * t.x + B * t.y) * m; bead += m;
    }
    float steep = smoothstep(0.75, 0.3, abs(N.y)) * smoothstep(0.35, 0.8, soaked) * w[i];
    if (steep > 0.01) {
      const vec2 WIDE = vec2(0.17, 0.26); float slip = uTime * 0.05 * uSoak.w; vec4 f = textureGrad(tFlows, q / WIDE - vec2(0.0, slip), qx / WIDE, qy / WIDE); float some = smoothstep(0.52, 0.72, wNoise(q * vec2(26.0, 3.0) - vec2(0.0, uTime * 0.12 * uSoak.w)));
      float m = smoothstep(0.25, 0.6, f.b) * some * steep * (1.0 - 0.7 * soft); vec2 t = f.rg * 2.0 - 1.0; bend += (A * t.x + B * t.y) * m * 0.7; run += m;
    }
  }
  float film = soaked * mix(0.7, 1.0, top); bead = min(bead, 1.0); run = min(run, 1.0); float water = max(bead, run) * smoothstep(9.0, 4.0, far) * smoothstep(0.05, 0.4, ao);
  albedo = mix(albedo, pow(max(albedo, vec3(0.0)), vec3(1.18)) * 0.66, film * soft); rough = mix(rough, 0.12 + rough * 0.5, film * 0.7);
  // A drop gathers the light of the sky at its lower edge and is dark at the upper one.
  albedo *= mix(1.0, clamp(0.92 - bend.y * 1.1, 0.7, 1.6), water); n = normalize(mix(n, N, water * 0.6) + bend * 1.25 * smoothstep(9.0, 4.0, far)); rough = mix(rough, 0.07, water); metal *= 1.0 - 0.5 * water; ao = mix(ao, 1.0, water * 0.5);
  skyish = max(film * 0.35 * smoothstep(-0.1, 0.7, N.y), water); gleam = water;
}
#endif
void main() {
  vec4 c = texture(tColor, vUv);
  #ifdef MASK
    if (c.a < uCut) discard;
  #endif
  vec3 nr = texture(tNormal, vUv).rgb;
  vec3 ts = decodeNormal(nr.rg), N = normalize(vNormal);
  if (!gl_FrontFacing) N = -N;
  vec3 n = normalize(vTangent * ts.x + vBitangent * ts.y + N * ts.z), v = normalize(cameraPosition - vWorld);
  float rough = uRough, metal = texture(tMetal, vUv).g, ao = texture(tAo, vUv).r;
  #ifdef ROUGH_B
    rough = nr.b;
  #endif
  #ifdef COMPOSED // a skin put together by skins.js: display colours, and metal, roughness and shade in one texture
    c.rgb = pow(c.rgb, vec3(2.2));
    metal = texture(tMetal, vUv).r; rough = texture(tMetal, vUv).g; ao = texture(tMetal, vUv).b;
  #endif
  #ifdef METER // it shines by itself
    outColor = vec4(c.rgb * vDamp.y * 0.8, 1.0); return;
  #endif
  #ifdef FLAME // light alone, added to what is behind it
    outColor = vec4(c.rgb * uTint * uGlow, 1.0); return;
  #endif
  vec3 base = c.rgb * uTint; float cover_ = 1.0;
  float edge = pow(1.0 - max(dot(n, v), 0.0), 3.0);
  #ifdef CLEAR
    cover_ = mix(c.a * uClear, 1.0, edge);
  #endif
  #ifdef LIQUID // a bottle: the mask tells glass from its label, and the glass is darker where there is something in it
    float glassy = texture(tMetal, vUv).r, under = smoothstep(0.003, -0.003, vLevel);
    metal = 0.0; rough = mix(0.8, 0.08, glassy);
    base *= mix(vec3(1.0), uLiquid, under * glassy);
    cover_ = mix(1.0, mix(0.6 + 0.25 * under, 1.0, edge), glassy);
  #endif
  #ifdef STICKERS
    // Each sticker is a small square in the weapon's sticker layout: place, size and turn come from the demo.
    {
      vec4 s = uStick[0], f = uFinish[0]; vec2 q = (vPlace - 0.5 - s.xy) * s.z; float a = s.w, sn = sin(a), cs = cos(a);
      q = vec2(cs * q.x + sn * q.y, cs * q.y - sn * q.x) + 0.5;
      vec4 t = textureGrad(tStick0, q, dFdx(vPlace) * s.z, dFdy(vPlace) * s.z);
      float on = step(0.0, q.x) * step(q.x, 1.0) * step(0.0, q.y) * step(q.y, 1.0) * step(0.001, s.z);
      // The alpha of a sticker says how well each part holds: low parts scrape off first, full ones never do.
      float cover = smoothstep(0.02, 0.078, t.a) * on;
      if (f.x > 0.0) {
        vec2 b = uBias[0];
        float hold = pow(clamp((t.a - 0.078) * 1.085, 0.0, 1.0), b.x * b.x), gone = clamp(f.x - hold, 0.0, 1.0), late = 0.25 + b.y * (b.y > 0.0 ? 0.25 : 0.125);
        float cut = clamp(gone * (1.0 + late) - late, 0.0, 1.0), grain = (1.0 - min(f.w, texture(tScratch, q).r)) * (1.0 - 0.5 * f.x);
        cover *= smoothstep(cut, cut + 0.1, grain);
        t.rgb *= mix(1.0, grain, f.x * 0.3);
      }
      vec3 paint = t.rgb * uStickTint[0];
      // Holographic stickers shift through the spectrum as the view turns.
      float hue = dot(n, v) * 2.2 + q.x * 0.6 + q.y * 0.4;
      paint = mix(paint, paint * 0.55 + 0.6 * (0.5 + 0.5 * cos(6.2832 * (hue + vec3(0.0, 0.33, 0.67)))) * (0.25 + dot(paint, vec3(0.33))), f.y * 0.6);
      base = mix(base, paint, cover); metal = mix(metal, f.z * 0.7, cover); rough = mix(rough, 0.45 - 0.2 * f.y, cover);
    }
{
      vec4 s = uStick[1], f = uFinish[1]; vec2 q = (vPlace - 0.5 - s.xy) * s.z; float a = s.w, sn = sin(a), cs = cos(a);
      q = vec2(cs * q.x + sn * q.y, cs * q.y - sn * q.x) + 0.5;
      vec4 t = textureGrad(tStick1, q, dFdx(vPlace) * s.z, dFdy(vPlace) * s.z);
      float on = step(0.0, q.x) * step(q.x, 1.0) * step(0.0, q.y) * step(q.y, 1.0) * step(0.001, s.z);
      // The alpha of a sticker says how well each part holds: low parts scrape off first, full ones never do.
      float cover = smoothstep(0.02, 0.078, t.a) * on;
      if (f.x > 0.0) {
        vec2 b = uBias[1];
        float hold = pow(clamp((t.a - 0.078) * 1.085, 0.0, 1.0), b.x * b.x), gone = clamp(f.x - hold, 0.0, 1.0), late = 0.25 + b.y * (b.y > 0.0 ? 0.25 : 0.125);
        float cut = clamp(gone * (1.0 + late) - late, 0.0, 1.0), grain = (1.0 - min(f.w, texture(tScratch, q).r)) * (1.0 - 0.5 * f.x);
        cover *= smoothstep(cut, cut + 0.1, grain);
        t.rgb *= mix(1.0, grain, f.x * 0.3);
      }
      vec3 paint = t.rgb * uStickTint[1];
      // Holographic stickers shift through the spectrum as the view turns.
      float hue = dot(n, v) * 2.2 + q.x * 0.6 + q.y * 0.4;
      paint = mix(paint, paint * 0.55 + 0.6 * (0.5 + 0.5 * cos(6.2832 * (hue + vec3(0.0, 0.33, 0.67)))) * (0.25 + dot(paint, vec3(0.33))), f.y * 0.6);
      base = mix(base, paint, cover); metal = mix(metal, f.z * 0.7, cover); rough = mix(rough, 0.45 - 0.2 * f.y, cover);
    }
{
      vec4 s = uStick[2], f = uFinish[2]; vec2 q = (vPlace - 0.5 - s.xy) * s.z; float a = s.w, sn = sin(a), cs = cos(a);
      q = vec2(cs * q.x + sn * q.y, cs * q.y - sn * q.x) + 0.5;
      vec4 t = textureGrad(tStick2, q, dFdx(vPlace) * s.z, dFdy(vPlace) * s.z);
      float on = step(0.0, q.x) * step(q.x, 1.0) * step(0.0, q.y) * step(q.y, 1.0) * step(0.001, s.z);
      // The alpha of a sticker says how well each part holds: low parts scrape off first, full ones never do.
      float cover = smoothstep(0.02, 0.078, t.a) * on;
      if (f.x > 0.0) {
        vec2 b = uBias[2];
        float hold = pow(clamp((t.a - 0.078) * 1.085, 0.0, 1.0), b.x * b.x), gone = clamp(f.x - hold, 0.0, 1.0), late = 0.25 + b.y * (b.y > 0.0 ? 0.25 : 0.125);
        float cut = clamp(gone * (1.0 + late) - late, 0.0, 1.0), grain = (1.0 - min(f.w, texture(tScratch, q).r)) * (1.0 - 0.5 * f.x);
        cover *= smoothstep(cut, cut + 0.1, grain);
        t.rgb *= mix(1.0, grain, f.x * 0.3);
      }
      vec3 paint = t.rgb * uStickTint[2];
      // Holographic stickers shift through the spectrum as the view turns.
      float hue = dot(n, v) * 2.2 + q.x * 0.6 + q.y * 0.4;
      paint = mix(paint, paint * 0.55 + 0.6 * (0.5 + 0.5 * cos(6.2832 * (hue + vec3(0.0, 0.33, 0.67)))) * (0.25 + dot(paint, vec3(0.33))), f.y * 0.6);
      base = mix(base, paint, cover); metal = mix(metal, f.z * 0.7, cover); rough = mix(rough, 0.45 - 0.2 * f.y, cover);
    }
{
      vec4 s = uStick[3], f = uFinish[3]; vec2 q = (vPlace - 0.5 - s.xy) * s.z; float a = s.w, sn = sin(a), cs = cos(a);
      q = vec2(cs * q.x + sn * q.y, cs * q.y - sn * q.x) + 0.5;
      vec4 t = textureGrad(tStick3, q, dFdx(vPlace) * s.z, dFdy(vPlace) * s.z);
      float on = step(0.0, q.x) * step(q.x, 1.0) * step(0.0, q.y) * step(q.y, 1.0) * step(0.001, s.z);
      // The alpha of a sticker says how well each part holds: low parts scrape off first, full ones never do.
      float cover = smoothstep(0.02, 0.078, t.a) * on;
      if (f.x > 0.0) {
        vec2 b = uBias[3];
        float hold = pow(clamp((t.a - 0.078) * 1.085, 0.0, 1.0), b.x * b.x), gone = clamp(f.x - hold, 0.0, 1.0), late = 0.25 + b.y * (b.y > 0.0 ? 0.25 : 0.125);
        float cut = clamp(gone * (1.0 + late) - late, 0.0, 1.0), grain = (1.0 - min(f.w, texture(tScratch, q).r)) * (1.0 - 0.5 * f.x);
        cover *= smoothstep(cut, cut + 0.1, grain);
        t.rgb *= mix(1.0, grain, f.x * 0.3);
      }
      vec3 paint = t.rgb * uStickTint[3];
      // Holographic stickers shift through the spectrum as the view turns.
      float hue = dot(n, v) * 2.2 + q.x * 0.6 + q.y * 0.4;
      paint = mix(paint, paint * 0.55 + 0.6 * (0.5 + 0.5 * cos(6.2832 * (hue + vec3(0.0, 0.33, 0.67)))) * (0.25 + dot(paint, vec3(0.33))), f.y * 0.6);
      base = mix(base, paint, cover); metal = mix(metal, f.z * 0.7, cover); rough = mix(rough, 0.45 - 0.2 * f.y, cover);
    }
{
      vec4 s = uStick[4], f = uFinish[4]; vec2 q = (vPlace - 0.5 - s.xy) * s.z; float a = s.w, sn = sin(a), cs = cos(a);
      q = vec2(cs * q.x + sn * q.y, cs * q.y - sn * q.x) + 0.5;
      vec4 t = textureGrad(tStick4, q, dFdx(vPlace) * s.z, dFdy(vPlace) * s.z);
      float on = step(0.0, q.x) * step(q.x, 1.0) * step(0.0, q.y) * step(q.y, 1.0) * step(0.001, s.z);
      // The alpha of a sticker says how well each part holds: low parts scrape off first, full ones never do.
      float cover = smoothstep(0.02, 0.078, t.a) * on;
      if (f.x > 0.0) {
        vec2 b = uBias[4];
        float hold = pow(clamp((t.a - 0.078) * 1.085, 0.0, 1.0), b.x * b.x), gone = clamp(f.x - hold, 0.0, 1.0), late = 0.25 + b.y * (b.y > 0.0 ? 0.25 : 0.125);
        float cut = clamp(gone * (1.0 + late) - late, 0.0, 1.0), grain = (1.0 - min(f.w, texture(tScratch, q).r)) * (1.0 - 0.5 * f.x);
        cover *= smoothstep(cut, cut + 0.1, grain);
        t.rgb *= mix(1.0, grain, f.x * 0.3);
      }
      vec3 paint = t.rgb * uStickTint[4];
      // Holographic stickers shift through the spectrum as the view turns.
      float hue = dot(n, v) * 2.2 + q.x * 0.6 + q.y * 0.4;
      paint = mix(paint, paint * 0.55 + 0.6 * (0.5 + 0.5 * cos(6.2832 * (hue + vec3(0.0, 0.33, 0.67)))) * (0.25 + dot(paint, vec3(0.33))), f.y * 0.6);
      base = mix(base, paint, cover); metal = mix(metal, f.z * 0.7, cover); rough = mix(rough, 0.45 - 0.2 * f.y, cover);
    }
  #endif
  float sun = sunShadow(vWorld, N);
  int volume = int(floor(vProbe + 0.5)); vec3 around = volume >= 0 && uProbeSize.w > 0.0 ? probeLight(vWorld, n, volume) : skyLight(n) * mix(0.6, 1.0, sun);
  #ifdef WEATHER
    if (uSoak.z > 0.0) weathered(base, n, rough, metal, ao, N, vWorld, 0.55, uTime);
    if (vDamp.x > 0.004 || vDamp.y > 0.0) beaded(base, n, rough, metal, ao, N, vDamp.x, vDamp.y > 0.0 ? smoothstep(vDamp.y, vDamp.y - 0.09, vRest.y) : 0.0, uint(vDamp.z + 0.5));
  #endif
  vec3 lit = shade(vWorld, base, n, v, clamp(rough, 0.05, 1.0), metal, around + burning(vWorld, n), sun, ao, volume);
  #ifdef WEATHER
    if (gleam > 0.0) lit += skyColor(vec3(0.0, 1.0, 0.0), 5.0) * gleam * (pow(max(dot(n, normalize(v + normalize(vec3(-v.z * 0.5, 1.0, v.x * 0.5)))), 0.0), 48.0) * 2.2 + 0.05 * pow(1.0 - max(dot(n, v), 0.0), 3.0)) * mix(0.2, 1.0, min(dot(around, vec3(0.4)) / max(dot(uSkyUp * uLit.rgb, vec3(0.333)), 1e-3), 1.0)); // a spark of the sky in every drop
  #endif
  #ifdef DISPLAY
    lit += base * 1.1;
  #endif
  lit += vMark.rgb * vMark.a * pow(1.0 - max(dot(n, v), 0.0), 2.0);
  outColor = vec4(finish(lit, vWorld), cover_);
  #if !defined(CLEAR) && !defined(LIQUID)
    outColor.a = glossy;
  #endif
}