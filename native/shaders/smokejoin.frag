
in vec2 vUv; out vec4 outColor; uniform sampler2D tScene, tSmoke, tDepth; uniform vec2 uPlanes;
float far(vec2 uv) { float z = texture(tDepth, uv).r; if (z < 0.02) return 0.2 / (10.01 - (z * 2.0 - 0.02) / 0.02 * 9.99); return uPlanes.x * uPlanes.y / (uPlanes.y - z * (uPlanes.y - uPlanes.x)); }
void main() {
  // The smoke is worked out at half size. Neighbours at another depth do not count, so edges in front of it stay clean.
  vec2 px = 1.0 / vec2(textureSize(tSmoke, 0)); float here = far(vUv), w = 0.0; vec4 s = vec4(0.0);
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) { vec2 uv = vUv + vec2(x, y) * px * 0.75; float k = (x == 0 ? 2.0 : 1.0) * (y == 0 ? 2.0 : 1.0) / (0.02 + abs(far(uv) - here) / (here + 0.1)); s += texture(tSmoke, uv) * k; w += k; }
  s /= w;
  vec4 c = texture(tScene, vUv); outColor = vec4(c.rgb * (1.0 - s.a) + s.rgb, c.a * (1.0 - s.a));
}