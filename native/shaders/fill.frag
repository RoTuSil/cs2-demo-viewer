in vec2 vUv; out vec4 outColor; uniform sampler2D tFrom, tDepth; uniform mat4 uThen, uNext; uniform vec3 uBent; // where a spot was half a step ago and where it will be; the lens: half its angle, the tangent it is taken from, the shape of the picture
// Between two moments that are laid over each other the camera went on. Every spot of the scene is drawn out along the way it takes in the picture until the next moment, so that few moments look like many.
vec2 straight(vec2 uv) { vec2 k = vec2(uBent.z, 1.0), p = (uv * 2.0 - 1.0) * k; if (uBent.x > 0.0) { float r = length(p); if (r > 1e-4) p *= tan(min(r * uBent.x, 1.4)) / uBent.y / r; } return p / k; }
vec2 seen(vec2 ndc) { vec2 k = vec2(uBent.z, 1.0), p = ndc * k; if (uBent.x > 0.0) { float r = length(p); if (r > 1e-4) p *= atan(r * uBent.y) / uBent.x / r; } return p / k * 0.5 + 0.5; }
float deep(vec2 uv) { return textureLod(tDepth, straight(uv) * 0.5 + 0.5, 0.0).r; }
void main() {
  vec2 at = straight(vUv), size = vec2(textureSize(tFrom, 0)); float z = textureLod(tDepth, at * 0.5 + 0.5, 0.0).r; vec3 own = textureLod(tFrom, vUv, 0.0).rgb; outColor = vec4(own, 1.0);
  if (z <= 0.02) return; // hands and what they hold go along with the camera
  vec4 a = uThen * vec4(at, z * 2.0 - 1.0, 1.0), b = uNext * vec4(at, z * 2.0 - 1.0, 1.0); if (a.w <= 0.0 || b.w <= 0.0) return;
  vec2 from = seen(a.xy / a.w), to = seen(b.xy / b.w); float far = length((to - from) * size); if (far < 0.8) return; if (far > 400.0) { vec2 mid = vUv; float k = 400.0 / far; from = mid + (from - mid) * k; to = mid + (to - mid) * k; far = 400.0; }
  int n = int(clamp(ceil(far * 0.6), 2.0, 28.0)); float dice = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))); vec4 sum = vec4(own, 1.0) * 0.001;
  for (int i = 0; i < n; i++) { vec2 uv = mix(from, to, (float(i) + dice) / float(n)); if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0))) || deep(uv) <= 0.02) continue; sum += vec4(textureLod(tFrom, uv, 0.0).rgb, 1.0); }
  outColor = vec4(sum.rgb / sum.a, 1.0);
}
