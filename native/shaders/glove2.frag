
in vec2 vUv;
layout(location = 0) out vec4 outColor; layout(location = 1) out vec4 outSurface;
uniform sampler2D tLayer, tTint, tHollow, tPattern, tTop1, tTop2, tTop3, tTop4, tUnder1, tUnder2, tUnder3, tUnder4;
uniform vec4 uId[8]; uniform float uIdPattern[8]; uniform vec2 uUv[4]; uniform vec4 uBright, uSat, uTopTint[4]; uniform mat3 uPattern; uniform float uWear;
/** Colour of a fabric, and its light and dark relative to its own average. */
vec4 adjust(vec4 c, int i) { c.rgb = mix(vec3(dot(c.rgb, vec3(0.3, 0.6, 0.1))), c.rgb, uSat[i]) * uBright[i]; return vec4(c.rgb * mix(vec3(1.0), uTopTint[i].rgb, max(uTopTint[i].a, 1.0 - uSat[i])), c.a); }
vec4 fabric(sampler2D t, vec2 uv) { vec3 c = texture(t, uv).rgb, mean = textureLod(t, uv, 20.0).rgb; const vec3 L = vec3(0.3, 0.6, 0.1); return vec4(c, dot(c, L) / max(dot(mean, L), 0.01)); }
void main() {
  vec3 m = texture(tLayer, vUv).rgb, shade = texture(tHollow, vUv).rgb; vec4 w = vec4(m, clamp(1.0 - m.r - m.g - m.b, 0.0, 1.0)); w /= max(w.x + w.y + w.z + w.w, 1e-3);
  int id = clamp(int(textureLod(tTint, vUv, 0.0).r * 8.0), 0, 7);
  vec4 top = adjust(fabric(tTop1, vUv * uUv[0]), 0) * w.x + adjust(fabric(tTop2, vUv * uUv[1]), 1) * w.y + adjust(fabric(tTop3, vUv * uUv[2]), 2) * w.z + adjust(fabric(tTop4, vUv * uUv[3]), 3) * w.w;
  vec4 under = fabric(tUnder1, vUv * uUv[0]) * w.x + fabric(tUnder2, vUv * uUv[1]) * w.y + fabric(tUnder3, vUv * uUv[2]) * w.z + fabric(tUnder4, vUv * uUv[3]) * w.w;
  vec3 c = mix(top.rgb, uId[id].rgb * clamp(top.a, 0.4, 1.6), uId[id].a);
  vec4 p = texture(tPattern, (uPattern * vec3(vUv, 1.0)).xy);
  c = mix(c, p.rgb * clamp(top.a, 0.6, 1.3), p.a * uIdPattern[id]);
  // Edges and touched spots wear through to the layer underneath.
  float rub = smoothstep(1.02 - uWear * 0.55, 1.12 - uWear * 0.4, shade.g + shade.b * 0.35);
  c = mix(c, under.rgb, rub);
  outColor = vec4(pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2)), 1.0); outSurface = vec4(0.0, 0.65, shade.r, 1.0);
}