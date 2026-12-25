in vec2 vUv; flat in vec4 vColor; flat in float vKind; out vec4 outColor; uniform sampler2D tWire, tFlame, tArc;
// The colours an arc on a body has, from its dim edge to its core.
vec3 hue(float x) { vec3 a = vec3(0.0, 0.376, 1.0), b = vec3(0.434, 0.552, 0.730), c = vec3(0.0, 1.0, 1.0); return x < 0.261 ? mix(a, b, x / 0.261) : mix(b, c, clamp((x - 0.261) / 0.506, 0.0, 1.0)); }
void main() {
  vec3 c; float x = vUv.x * 2.0 - 1.0;
  if (vKind < 0.5) c = vColor.rgb * texture(tWire, vUv).a * (0.3 + 0.9 * texture(tFlame, vec2(vUv.x, vUv.y * 0.6)).a);
  else if (vKind < 1.5) { vec4 t = texture(tArc, vUv); float l = t.r * t.a; c = hue(l) * l * vColor.rgb; }
  else c = vColor.rgb * exp(-x * x * 7.0) * (1.0 - x * x);
  outColor = vec4(c * vColor.a, 0.0);
}
