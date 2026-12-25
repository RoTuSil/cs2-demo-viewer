in vec2 vUv; out vec4 outColor;
uniform sampler2D tScene; void main() {
  float s = 0.0; vec2 px = 1.0 / vec2(64.0);
  for (int i = 0; i < 16; i++) { vec3 c = textureLod(tScene, vUv + (vec2(i & 3, i >> 2) - 1.5) * 0.25 * px, 0.0).rgb; s += log2(max(dot(c, vec3(0.2125, 0.7154, 0.0721)), 0.005)); }
  outColor = vec4(s / 16.0); }