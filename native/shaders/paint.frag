
in vec2 vUv;
layout(location = 0) out vec4 outColor; layout(location = 1) out vec4 outSurface;
uniform sampler2D tBase, tBaseRough, tMasks, tAo, tPosition, tSurface, tPattern, tWear, tGrunge, tRough, tZones;
uniform mat3 uPattern, uWearAt, uGrungeAt; uniform vec3 uC0, uC1, uC2, uC3;
uniform float uWear, uPaintRough, uPaintMetal, uBright; uniform int uStyle; uniform ivec2 uEdge; uniform bool uHasRough, uHasZones;

vec3 toLinear(vec3 c) { return pow(c, vec3(2.2)); }
vec3 blend(vec3 m) { return mix(mix(mix(uC0, uC1, m.r), uC2, m.g), uC3, m.b); }
vec2 at(mat3 m, vec2 p) { return (m * vec3(p, 1.0)).xy; }
/** Gradients stop at the edge of their picture (2) instead of repeating (0) or turning back (1). */
float edge1(float x, int mode) { return mode == 0 ? x : mode == 1 ? abs(mod(x + 1.0, 2.0) - 1.0) : clamp(x, 0.002, 0.998); }
vec3 draw(vec2 p) { vec2 q = at(uPattern, p), e = vec2(edge1(q.x, uEdge.x), edge1(q.y, uEdge.y)); return textureGrad(tPattern, e, dFdx(q), dFdy(q)).rgb; }

/** Spray paint: the pattern is thrown at the weapon from three sides. */
vec3 sprayed() {
  vec3 p = texture(tPosition, vUv).xyz, n = texture(tSurface, vUv).xyz * 2.0 - 1.0;
  vec3 w = pow(abs(n), vec3(4.0)); w /= w.x + w.y + w.z + 1e-4;
  // The position map runs along the barrel in Y and up in Z.
  vec3 side = draw(p.yz);
  return uStyle == 5 ? side : side * w.x + draw(p.xz) * w.y + draw(p.yx) * w.z;
}

void main() {
  vec3 base = texture(tBase, vUv).rgb; vec2 rm = texture(tBaseRough, vUv).rg;
  vec4 ao = texture(tAo, vUv); vec3 masks = texture(tMasks, vUv).rgb, zone = uHasZones ? texture(tZones, vUv).rgb : masks;
  vec3 pattern = uStyle == 2 || uStyle == 5 ? sprayed() : draw(vUv);
  float wearTex = texture(tWear, at(uWearAt, vUv)).r; vec4 grunge = texture(tGrunge, at(uGrungeAt, vUv));
  float edge = ao.r, metalPart = masks.r;

  vec3 paint; float metal = 0.0, area = 1.0;
  if (uStyle == 0) paint = blend(zone);
  else if (uStyle == 1 || uStyle == 2) paint = blend(pattern);
  else if (uStyle == 3) { paint = uC0; metal = 1.0; area = metalPart; }
  else if (uStyle == 4 || uStyle == 5) { paint = blend(pattern); metal = 1.0; area = metalPart; }
  else if (uStyle == 6) paint = toLinear(pattern);
  else if (uStyle == 7) { paint = toLinear(pattern) * uC0; metal = 1.0; area = metalPart; }
  else { paint = toLinear(pattern); metal = metalPart; }
  metal = max(metal, uPaintMetal < 0.0 ? 0.0 : uPaintMetal * (uStyle == 6 ? 0.0 : 1.0));
  paint *= uBright;

  float rough = uHasRough ? texture(tRough, vUv).r : uPaintRough;
  // Paint chips at raised edges first; metal finishes darken and lose their shine instead.
  float worn = smoothstep(-0.04, 0.05, uWear * (0.42 + 1.5 * max(edge - 0.5, 0.0)) + wearTex - 1.0);
  float dirt = (1.0 - grunge.r) * uWear * 0.9;
  if (metal > 0.5) {
    float age = clamp(uWear * (0.35 + 0.9 * (1.0 - wearTex) + 0.5 * (1.0 - ao.g)), 0.0, 1.0);
    if (uStyle >= 7) paint = mix(paint, paint * uC3, age * 0.75);
    else paint *= mix(1.0, 0.45, age);
    rough = mix(rough, 0.75, age * 0.7);
  }
  float chip = worn * (metal > 0.5 ? 0.35 : 1.0);
  float cover = area * (1.0 - chip) * (1.0 - smoothstep(0.4, 0.6, ao.a));
  vec3 color = mix(base, paint, cover);
  color *= (1.0 - dirt * 0.7);
  outColor = vec4(pow(clamp(color, 0.0, 1.0), vec3(1.0 / 2.2)), 1.0);
  outSurface = vec4(mix(rm.g, metal, cover), mix(rm.r, rough, cover) + dirt * 0.2, ao.g, 1.0);
}