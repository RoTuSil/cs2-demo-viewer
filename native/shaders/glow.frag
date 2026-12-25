
in vec2 vP; in vec4 vColor, vShape; in vec3 vWorld; out vec4 outColor; uniform float uTime;
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
float noise(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f); return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y); }
float fbm(vec2 p) { return noise(p) * 0.55 + noise(p * 2.1) * 0.3 + noise(p * 4.3) * 0.15; }
void main() {
  float r = length(vP), seed = vShape.z; vec4 c = vColor;
  if (vShape.y < 0.5) { // smoke puff
    float n = fbm(vP * 1.6 + seed * 17.0 + uTime * 0.05);
    c.a *= smoothstep(1.0, 0.25, r + (n - 0.5) * 0.7);
    c.rgb *= 0.72 + 0.4 * n + 0.18 * vP.y;
  } else if (vShape.y < 1.5) c.a *= pow(max(1.0 - r, 0.0), 1.6); // glow
  else { // flame
    vec2 q = vec2(vP.x, vP.y * 0.5 + 0.5);
    float n = fbm(vec2(q.x * 2.2 + seed * 9.0, q.y * 1.8 - uTime * 1.9 + seed * 5.0));
    float f = smoothstep(0.12, 0.6, n * 1.5 - q.y * 0.95 - abs(q.x) * (0.55 + q.y * 0.7) + 0.12);
    c.rgb = mix(vec3(0.95, 0.24, 0.03), vec3(1.0, 0.83, 0.42), f * (1.0 - q.y)); c.a *= f;
  }
  if (c.a < 0.004) discard;
  outColor = c;
}