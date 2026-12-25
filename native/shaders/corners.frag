
in vec2 vUv; out vec4 outColor; uniform highp sampler2D tDepth; uniform vec4 uLens, uFine; // half the angle across and up: of the picture, and of the hands
vec4 spot(vec2 uv) { float z = textureLod(tDepth, uv, 0.0).r; vec2 q = uv * 2.0 - 1.0; return z < 0.0 ? vec4(q * uLens.zw * -z, -z, 1.0) : vec4(q * uLens.xy * z, z, 0.0); }
void main() {
  vec4 p = spot(vUv); if (p.z > 160.0) { outColor = vec4(1.0, p.z, 0.0, 1.0); return; }
  vec2 px = 1.0 / vec2(textureSize(tDepth, 0)); vec4 l = spot(vUv - vec2(px.x, 0.0)), r = spot(vUv + vec2(px.x, 0.0)), d = spot(vUv - vec2(0.0, px.y)), u = spot(vUv + vec2(0.0, px.y));
  vec3 a = abs(l.z - p.z) < abs(r.z - p.z) ? p.xyz - l.xyz : r.xyz - p.xyz, b = abs(d.z - p.z) < abs(u.z - p.z) ? p.xyz - d.xyz : u.xyz - p.xyz, n = normalize(cross(b, a)); // z points away from the camera
  float reach = p.w > 0.5 ? 0.055 : mix(0.62, 1.1, uFine.w); vec2 span = reach / p.z / (p.w > 0.5 ? uLens.zw : uLens.xy) * 0.5; float big = span.y / px.y; if (big > 90.0) { span *= 90.0 / big; } if (big < 2.0) { outColor = vec4(1.0, p.z, 0.0, 1.0); return; }
  float turn = 6.2832 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))), sum = 0.0; int COUNT = uFine.x > 0.5 ? 30 : 14;
  for (int i = 0; i < COUNT; i++) {
    float t = (float(i) + 0.5) / float(COUNT), w = turn + float(i) * 2.39996; vec4 q = spot(vUv + vec2(cos(w), sin(w)) * span * (0.12 + 0.88 * t)); if (q.w != p.w) continue;
    vec3 v = q.xyz - p.xyz; float m = dot(v, v), k = max(1.0 - m / (reach * reach), 0.0); sum += k * max(dot(v, n) / sqrt(m + 1e-8) - 0.06, 0.0);
  }
  float open = 1.0 - sum * mix(2.4, 2.2, uFine.w) / float(COUNT); outColor = vec4(pow(clamp(open, 0.0, 1.0), 1.5), p.z, 0.0, 1.0);
}