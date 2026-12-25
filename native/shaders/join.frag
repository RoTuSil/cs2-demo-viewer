in vec2 vUv; out vec4 outColor;
uniform sampler2D tFrom, tWide; uniform vec3 uWide, uOwn; void main() {
  vec2 px = 1.55 / vec2(textureSize(tWide, 0)); vec3 w = texture(tWide, vUv).rgb * 0.25;
  for (int i = 0; i < 4; i++) { vec2 a = vec2(i & 1, i >> 1) * 2.0 - 1.0; w += texture(tWide, vUv + a * px).rgb * 0.0625 + texture(tWide, vUv + (i < 2 ? vec2(a.x, 0.0) : vec2(0.0, a.x)) * px).rgb * 0.125; }
  outColor = vec4(w * uWide + texture(tFrom, vUv).rgb * uOwn, 1.0); }