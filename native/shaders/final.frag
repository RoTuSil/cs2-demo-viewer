in vec2 vUv; out vec4 outColor;
precision highp sampler3D;
uniform sampler2D tScene, tBloom, tExposure; uniform sampler3D tTable; uniform vec4 uCurveA, uCurveB; uniform vec3 uShare; uniform float uTable; uniform vec3 uScope; uniform sampler2D tBurnt; uniform vec2 uGlare; uniform vec4 uLook; uniform vec2 uMore; uniform vec3 uBent; uniform vec4 uReal; uniform vec3 uWhite; uniform sampler2D tStar; uniform float uStar; // contrast, colour, warmth and dark corners; grain and what changes it. All zero: as in the game
vec3 curve(vec3 x) { return (x * (uCurveA.x * x + uCurveA.y * uCurveA.z) + uCurveA.w * uCurveB.x) / (x * (uCurveA.x * x + uCurveA.y) + uCurveA.w * uCurveB.y) - uCurveB.x / uCurveB.y; }
/** What a photograph makes of light: brightness is squeezed evenly, and whatever is very bright loses its colour. The curve is AgX by Troy Sobotka, in the short form by Benjamin Wrensch. */
vec3 photograph(vec3 v) {
  v = mat3(0.842479062253094, 0.0423282422610123, 0.0423756549057051, 0.0784335999999992, 0.878468636469772, 0.0784336, 0.0792237451477643, 0.0791661274605434, 0.879142973793104) * v;
  v = (clamp(log2(max(v, 1e-10)), -12.47393, 4.026069) + 12.47393) / 16.499999; vec3 a = v * v, b = a * a;
  v = 15.5 * b * a - 40.14 * b * v + 31.96 * b - 6.868 * a * v + 0.4298 * a + 0.1191 * v - 0.00232;
  v = pow(max(v, 0.0), vec3(1.72)); float l = dot(v, vec3(0.2126, 0.7152, 0.0722)); v = max(l + 1.2 * (v - l), 0.0);
  return clamp(mat3(1.19687900512017, -0.0528968517574562, -0.0529716355144438, -0.0980208811401368, 1.15190312990417, -0.0980434501171241, -0.0990297440797205, -0.0989611768448433, 1.15107367264116) * v, 0.0, 1.0);
}
void main() {
  float e = exp2(texelFetch(tExposure, ivec2(0), 0).r); vec2 at = vUv; vec3 c;
  if (uBent.x > 0.0) {
    // A lens that bends: angles from the middle become distances on the picture. Its glass splits colours towards the rim, and the sensor sharpens what it gets.
    vec2 p = (vUv * 2.0 - 1.0) * vec2(uBent.z, 1.0); float r = length(p); vec2 way = r > 1e-4 ? p / r / vec2(uBent.z, 1.0) : vec2(0.0), px = 1.0 / vec2(textureSize(tScene, 0)); vec3 s = tan(min(r * uBent.x * (1.0 + vec3(0.0028, 0.0, -0.0028) * r * r), 1.4)) / uBent.y;
    at = way * s.g * 0.5 + 0.5; c = vec3(texture(tScene, way * s.r * 0.5 + 0.5).r, texture(tScene, at).g, texture(tScene, way * s.b * 0.5 + 0.5).b);
    vec3 n = (texture(tScene, at + vec2(px.x, 0.0) * 1.4).rgb + texture(tScene, at - vec2(px.x, 0.0) * 1.4).rgb + texture(tScene, at + vec2(0.0, px.y) * 1.4).rgb + texture(tScene, at - vec2(0.0, px.y) * 1.4).rgb) * 0.25;
    float rim = r / length(vec2(uBent.z, 1.0)); c = mix(c + clamp(c - n, -0.25 * n, 0.35 * n) * 0.8, n, smoothstep(0.3, 0.75, rim)); // towards the rim much of the picture falls on little of it
    c = max(c, 0.0) * e * 1.12 * (1.0 - 0.85 * smoothstep(0.62, 1.04, rim));
  } else if (uReal.x > 0.0) {
    // Glass splits colours a little towards the rim, and the picture is as sharp as a sensor makes it.
    vec2 p = vUv - 0.5, px = 1.0 / vec2(textureSize(tScene, 0)); float r = dot(p, p); vec2 off = p * r * 0.0055;
    c = vec3(texture(tScene, vUv + off).r, texture(tScene, vUv).g, texture(tScene, vUv - off).b);
    vec3 n = (texture(tScene, vUv + vec2(px.x, 0.0)).rgb + texture(tScene, vUv - vec2(px.x, 0.0)).rgb + texture(tScene, vUv + vec2(0.0, px.y)).rgb + texture(tScene, vUv - vec2(0.0, px.y)).rgb) * 0.25;
    c = max(c + clamp(c - n, -0.2 * n, 0.25 * n) * 0.45, 0.0) * e;
  } else c = texture(tScene, vUv).rgb * e;
  vec3 b = texture(tBloom, at).rgb;
  if (uStar > 0.0) c += texture(tStar, vUv).rgb; // the plus around lamps, only in the program
  if (uReal.x > 0.0) {
    // Leaves are olive, not neon; bright light spreads in the film, more of it red; corners get less light.
    float l = dot(c, vec3(0.2126, 0.7152, 0.0722)), leaf = clamp((c.g - max(c.r, c.b)) / max(c.g, 1e-4) * 2.6, 0.0, 1.0); c = mix(c, mix(vec3(l), c, 0.62) * vec3(1.06, 0.88, 0.80), leaf);
    float top = max(c.r, max(c.g, c.b)), full = 1.0 - min(c.r, min(c.g, c.b)) / max(top, 1e-4); c = mix(c, vec3(l), 0.34 * smoothstep(0.55, 0.95, full) * smoothstep(0.0, 0.3, (c.b - c.r) / max(top, 1e-4))); // no blue paint is as pure as a painted texture
    c = mix(c, vec3(c.r * 0.92, c.g, c.b * 0.45), 0.42 * smoothstep(0.6, 0.95, full) * smoothstep(0.15, 0.5, (c.r - c.g) / max(top, 1e-4))); // and bright red and orange would come out pink
    c += b * vec3(0.10, 0.065, 0.045); c *= 1.0 - 0.34 * smoothstep(0.12, 0.62, dot((vUv - 0.5) * vec2(1.0, 0.86), (vUv - 0.5) * vec2(1.0, 0.86)) * 2.0);
    c = photograph(c * uWhite * 2.7);
    vec3 g = fract(vec3(gl_FragCoord.xyx + mod(uReal.z * 17.31, 511.0)) * vec3(0.1031, 0.1030, 0.0973)); g += dot(g, g.yzx + 33.33 + fract(uReal.z * 0.137)); float y = dot(c, vec3(0.333)); c += (fract((g.x + g.y) * g.z) - 0.5) * 0.028 * uReal.x * (1.0 - y) * smoothstep(0.0, 0.2, y + 0.05);
  } else {
  c = c * (1.0 - uShare.z) + b * (uShare.x + uShare.z);
  float white = exp2(uCurveB.z);
  c = curve(min(c * exp2(uCurveB.w) * 2.8, white)) / curve(vec3(white)).r;
  c = clamp(c, 0.0, 1.0); c = mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
  vec3 s = b * e; s = clamp(1.035 * s / (s + 0.187), 0.0, 1.0) * uShare.y; c += s - c * s;
  }
  if (uTable > 0.0 && uReal.x <= 0.0) c = texture(tTable, clamp(c, 0.0, 1.0) * (1.0 - 1.0 / uTable) + 0.5 / uTable).rgb;
  if (uLook != vec4(0.0) || uMore.x > 0.0) {
    float l = dot(c, vec3(0.2126, 0.7152, 0.0722)); c = max(mix(vec3(l), c, 1.0 + uLook.y), 0.0); c = clamp(c * vec3(1.0 + 0.13 * uLook.z, 1.0 + 0.015 * uLook.z, 1.0 - 0.15 * uLook.z), 0.0, 1.0);
    c = uLook.x >= 0.0 ? mix(c, c * c * (3.0 - 2.0 * c), uLook.x) : mix(c, c * 0.62 + 0.19, -uLook.x);
    c *= 1.0 - uLook.w * smoothstep(0.28, 0.86, length((vUv - 0.5) * vec2(1.25, 1.0)));
    vec3 g = fract(vec3(gl_FragCoord.xyx + mod(uMore.y * 17.31, 511.0)) * vec3(0.1031, 0.1030, 0.0973)); g += dot(g, g.yzx + 33.33 + fract(uMore.y * 0.137)); c += (fract((g.x + g.y) * g.z) - 0.5) * uMore.x * 0.2 * (1.0 - 0.6 * l);
  }
  if (uScope.x > 0.0) {
    vec2 p = (vUv * 2.0 - 1.0) * vec2(uScope.y, 1.0); float r = length(p), px = 2.0 / uScope.z, blur = uScope.x - 1.0, wide = px * (0.8 + 9.0 * blur);
    vec2 l = 1.0 - smoothstep(vec2(wide * 0.5), vec2(wide + px), abs(p)); c *= 1.0 - max(l.x, l.y) * mix(0.96, 0.28, blur);
    c *= (1.0 - smoothstep(0.965, 0.985, r)) * mix(1.0, 0.25, smoothstep(0.78, 0.98, r));
  }
  // A flashbang, as the game's own shader has it: white, and the picture of the moment it went off at four times its light, both added to what is there.
  if (uGlare != vec2(0.0)) {
    vec2 a = mix(uGlare / 12.92, pow((uGlare + 0.055) / 1.055, vec2(2.4)), step(0.04045, uGlare));
    c = clamp(c, 0.0, 1.0); c = mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c));
    c = clamp(c + pow(clamp(texture(tBurnt, vUv).rgb, 0.0, 1.0), vec3(2.2)) * a.y * 4.0 + a.x, 0.0, 1.0);
    c = mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
  }
  float d = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5;
  outColor = vec4(c + d / 255.0, 1.0); }