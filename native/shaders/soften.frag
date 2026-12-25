
in vec2 vUv; out vec4 outColor; uniform highp sampler2D tFrom;
void main() {
  vec2 px = 1.0 / vec2(textureSize(tFrom, 0)); vec2 c = textureLod(tFrom, vUv, 0.0).rg; float s = 0.0, w = 0.0;
  for (int y = -2; y <= 2; y++) for (int x = -2; x <= 2; x++) { vec2 q = textureLod(tFrom, vUv + vec2(x, y) * px, 0.0).rg; float k = 1.0 / (0.015 + abs(q.g - c.g) / c.g) / (1.0 + 0.25 * float(x * x + y * y)); s += q.r * k; w += k; }
  outColor = vec4(s / w, c.g, 0.0, 1.0);
}