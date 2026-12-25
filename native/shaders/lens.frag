
in vec2 vUv; out vec4 outColor; uniform sampler2D tScene; uniform highp sampler2D tDepth; uniform vec2 uPlanes; uniform vec3 uFocus; uniform vec4 uGlass; uniform float uSoft; uniform vec2 uMany; // distance, how wide the blur gets in pixels, and how far away hands count (0: always sharp); the middle of a scope's glass and its size; how many pixels all the rest blurs at least; if several pictures are laid over each other, how far this one is turned and by how much each needs less
float far(vec2 uv) { float z = textureLod(tDepth, uv, 0.0).r; return z < 0.02 ? (uFocus.z > 0.0 ? uFocus.z : uFocus.x) : uPlanes.x * uPlanes.y / (uPlanes.y - z * (uPlanes.y - uPlanes.x)); }
float wide(float z) { return max(min(abs(1.0 - uFocus.x / z) * uFocus.y * (z < uFocus.x ? 0.7 : 1.0), uFocus.y), uSoft); }
void main() {
  vec2 px = 1.0 / vec2(textureSize(tScene, 0)); vec3 c = textureLod(tScene, vUv, 0.0).rgb; if (uGlass.z > 0.0 && length((vUv - uGlass.xy) / uGlass.zw) < 0.985) { outColor = vec4(c, 1.0); return; } float z = far(vUv), own = wide(z), most = max(uFocus.y, uSoft), sum = 1.0, less = max(uMany.y, 1.0), r = 0.8 * (1.0 + 0.5 * fract(uMany.x * 0.37)), a = uMany.x + 6.2832 * smoothstep(2.5, 6.0, max(uFocus.y, uSoft)) * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
  for (int i = 0; i < 130 && r < most; i++, a += 2.39996323) {
    vec2 uv = vUv + vec2(cos(a), sin(a)) * px * r; vec3 s = min(textureLod(tScene, uv, 0.0).rgb, vec3(24.0)); float d = far(uv), w = wide(d); if (d > z) w = min(w, own * 2.0);
    c += mix(c / sum, s, smoothstep(r - 0.5, r + 0.5, w)); sum += 1.0; r += max(most * most / 260.0, 0.22) * less / r;
  }
  outColor = vec4(c / sum, 1.0);
}