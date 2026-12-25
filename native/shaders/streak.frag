in vec2 vUv; out vec4 outColor; uniform sampler2D tFrom; uniform vec4 uHow; // strength and the shape of the picture
// Light that passes a small opening with four edges spreads across each of them. Every spot of a lamp does so by itself: a bulb becomes a plus, a tube a curtain, and one that is far away hardly shows.
float speck(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f); vec4 h = fract(sin(vec4(dot(i, vec2(127.1, 311.7)), dot(i + vec2(1.0, 0.0), vec2(127.1, 311.7)), dot(i + vec2(0.0, 1.0), vec2(127.1, 311.7)), dot(i + 1.0, vec2(127.1, 311.7)))) * 43758.5453); return mix(mix(h.x, h.y, f.x), mix(h.z, h.w, f.x), f.y); }
vec3 arm(float angle, float reach, float dice) {
  vec2 way = vec2(cos(angle), sin(angle)) * 0.5 / vec2(uHow.y, 1.0); vec3 sum = vec3(0.0); float rows = float(textureSize(tFrom, 0).y);
  for (int i = 0; i < 36; i++) {
    float t = (float(i) + dice) / 36.0, d = reach * t * t, step_ = reach * 2.0 * t / 36.0; vec2 at = vUv + way * d; if (any(lessThan(at, vec2(0.0))) || any(greaterThan(at, vec2(1.0)))) break;
    float k = 0.26 / 0.016 * exp(-d / 0.016) + 0.40 / 0.060 * exp(-d / 0.060) + 0.34 / 0.19 * exp(-d / 0.19);
    vec3 split = 1.0 + 0.34 * smoothstep(0.02, 0.09, d) * cos(6.2832 * d / (0.060 * vec3(1.15, 1.0, 0.86))); // each colour has its bright and dark places elsewhere
    sum += textureLod(tFrom, at, max(log2(step_ * rows * 0.5), 0.0)).rgb * k * step_ * split * (1.0 - t);
  }
  return sum;
}
vec3 haze(float lod) { vec2 px = exp2(lod) / vec2(textureSize(tFrom, 0)); vec3 c = textureLod(tFrom, vUv, lod).rgb * 0.25; for (int i = 0; i < 4; i++) { vec2 a = vec2(i & 1, i >> 1) * 2.0 - 1.0; c += textureLod(tFrom, vUv + a * px * 0.5, lod).rgb * 0.125 + textureLod(tFrom, vUv + (i < 2 ? vec2(a.x, 0.0) : vec2(0.0, a.x)) * px, lod).rgb * 0.0625; } return c; }
void main() {
  float dice = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
  // The opening sits a little askew, and no edge is quite like the other.
  vec3 c = arm(0.045, 0.66, dice) * 1.0 + arm(3.1866, 0.58, dice) * 0.90 + arm(1.632, 0.52, dice) * 0.82 + arm(4.763, 0.60, dice) * 0.94;
  vec3 h = haze(2.0) * 0.30 + haze(3.0) * 0.27 + haze(4.0) * 0.22 + haze(5.0) * 0.21;
  // The glass before it is never clean.
  vec2 p = vUv * vec2(uHow.y, 1.0); float dirt = 0.72 + 0.30 * speck(p * 5.0) + 0.22 * speck(p * 13.0 + 7.0) + 0.14 * speck(p * 37.0);
  outColor = vec4((c * 0.33 + h * 0.20 * vec3(1.0, 0.95, 0.88)) * dirt * uHow.x, 1.0);
}
