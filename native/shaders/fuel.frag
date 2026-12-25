
in vec3 vWorld, vWhen; in float vFar; uniform float uAge, uMetal; uniform vec4 uCorner; uniform highp sampler2D tDistance; out vec4 outColor;
float rnd(vec2 p) { p = fract(p * vec2(0.1031, 0.1030)); p += dot(p, p.yx + 33.33); return fract((p.x + p.y) * p.x); }
float noise(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f); return mix(mix(rnd(i), rnd(i + vec2(1.0, 0.0)), f.x), mix(rnd(i + vec2(0.0, 1.0)), rnd(i + vec2(1.0, 1.0)), f.x), f.y); }
float rough(vec2 p) { return noise(p) * 0.5 + noise(p * 2.03 + 7.1) * 0.27 + noise(p * 4.1 + 3.7) * 0.15 + noise(p * 8.3 + 1.9) * 0.08; }
void main() {
  // Past the edge of a ledge there is no ground that could burn.
  float slope = fwidth(vFar); if (uCorner.z > 0.0) { float z = textureLod(tDistance, gl_FragCoord.xy * uCorner.xy, 0.0).r; if (z > 0.0 && z - vFar > 0.12 + 0.002 * vFar + 2.5 * slope) discard; }
  vec2 p = vWorld.xz; float n = rough(p * 2.6), fine = rough(p * 9.0 + 11.0);
  // The front runs ahead in some places and hangs back in others, and its outline is never round.
  float t = uAge - vWhen.x - (n - 0.45) * 0.55, inside = vWhen.z - (n * 0.75 + fine * 0.2) * 0.62;
  if (t <= 0.0 || inside <= 0.0) discard;
  float left = vWhen.y - uAge + (n - 0.5) * 0.5, body = smoothstep(0.0, 0.16, inside);
  float alive = smoothstep(0.0, 0.1, t) * smoothstep(0.0, 0.35, left);
  // What burns on the ground: licks that wander, brightest where the fire has just arrived and along its edge.
  float a = rough(p * 3.1 + vec2(uAge * 0.5, -uAge * 0.7)), b = rough(p * 4.3 - vec2(uAge * 0.6, uAge * 0.35) + 19.0), lick = smoothstep(0.34, 0.74, a * 0.55 + b * 0.55);
  float front = exp(-t * 4.0), rim = 1.0 - smoothstep(0.0, 0.14, inside), hot = clamp(lick * (0.45 + 0.9 * fine) + front * 0.75 + rim * 0.28 + smoothstep(0.6, 0.78, rough(p * 21.0 + uAge * 0.15)) * 0.5, 0.0, 1.5) * alive;
  vec3 glow = mix(vec3(0.80, 0.19, 0.04), vec3(1.0, 0.45, 0.12), smoothstep(0.25, 1.0, hot)); glow = mix(glow, vec3(1.0, 0.78, 0.38), smoothstep(0.95, 1.6, hot));
  // Black where it has burnt for a while; that stays when the flames are gone.
  float char_ = smoothstep(0.05, 0.8, t) * (0.72 + 0.42 * (fine - 0.3)) * smoothstep(0.0, 0.34, inside) * smoothstep(-16.0, -9.0, left) * mix(1.0, 0.4, alive); // hardly to be seen under the flames
  // Most of the light comes from the films of flames that lie on it.
  glow = mix(glow, vec3(1.0, 0.72, 0.42), uMetal) * mix(0.55, 0.3, uMetal);
  outColor = vec4(glow * hot * hot * 1.7 * body + vec3(0.010, 0.008, 0.007) * char_, clamp(char_, 0.0, 0.95));
}