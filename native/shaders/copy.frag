in vec2 vUv; layout(location = 0) out vec4 outColor; uniform sampler2D tFrom; uniform float uNormal; void main() {
  vec4 c = texture(tFrom, vUv);
  if (uNormal > 0.5) { vec2 e = c.rg * 2.0 - 1.0; vec2 v = vec2(e.x + e.y, e.x - e.y) * 0.5; vec3 n = normalize(vec3(v, max(1.0 - abs(v.x) - abs(v.y), 1e-3))); c = vec4(n * 0.5 + 0.5, 1.0); }
  outColor = c; }