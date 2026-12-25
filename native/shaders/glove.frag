
in vec2 vUv;
layout(location = 0) out vec4 outColor; layout(location = 1) out vec4 outSurface;
uniform sampler2D tMask, tHollow, tPattern, tD1, tD2, tD3, tD4;
uniform vec3 uTint[8]; uniform ivec4 uPalette; uniform int uReplace; uniform vec4 uScale, uMetalness; uniform mat3 uPattern; uniform float uWear;
void main() {
  vec4 m = texture(tMask, vUv), shade = texture(tHollow, vUv), w = vec4(m.rgb, clamp(1.0 - m.r - m.g - m.b, 0.0, 1.0));
  w /= max(w.x + w.y + w.z + w.w, 1e-3);
  vec2 d = texture(tD1, vUv * uScale.x * 4.0).rg * w.x + texture(tD2, vUv * uScale.y * 4.0).rg * w.y + texture(tD3, vUv * uScale.z * 4.0).rg * w.z + texture(tD4, vUv * uScale.w * 4.0).rg * w.w;
  int i = clamp(int(textureLod(tMask, vUv, 0.0).a * 8.0), 0, 7);
  vec3 c = uTint[i];
  if (i == uReplace) { vec3 p = texture(tPattern, (uPattern * vec3(vUv, 1.0)).xy).rgb; c = mix(mix(mix(uTint[uPalette.x], uTint[uPalette.y], p.r), uTint[uPalette.z], p.g), uTint[uPalette.w], p.b); }
  c *= clamp(d.r * 2.4, 0.45, 1.5);
  float rubbed = uWear * smoothstep(0.45, 0.8, shade.r);
  c = mix(c, vec3(dot(c, vec3(0.333))) * 1.2 + 0.03, rubbed * 0.6) * (1.0 - 0.35 * uWear * (1.0 - shade.g));
  outColor = vec4(pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2)), 1.0);
  outSurface = vec4(dot(w, uMetalness) * 0.5, clamp(d.g + 0.25, 0.3, 1.0), shade.g, 1.0);
}