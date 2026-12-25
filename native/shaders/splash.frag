
in vec2 vP; in vec4 vShade; flat in vec2 vAge; out vec4 outColor; uniform highp sampler2D tDepth, tSmokeFar; uniform vec2 uPlanes;
/** How much of something at the distance of this pixel is still to be seen: smoke in front of it hides it. */
float unhidden(float z) { vec2 s = textureLod(tSmokeFar, gl_FragCoord.xy / vec2(textureSize(tDepth, 0)), 0.0).rg; if (s.y < 0.004) return 1.0; float d = uPlanes.x * uPlanes.y / (uPlanes.y - z * (uPlanes.y - uPlanes.x)), m = s.x / s.y; return 1.0 - s.y * smoothstep(m - 0.6, m + 0.4, d); }
void main() {
  if (gl_FragCoord.z > texelFetch(tDepth, ivec2(gl_FragCoord.xy), 0).r) discard;
  // A crown of small drops that is thrown up and falls back, each drawn out along its way, and a little spray in the middle.
  float a = 0.0, t = vAge.x; vec2 p = vec2(vP.x, vP.y * 0.5 + 0.5);
  for (int i = 0; i < 7; i++) {
    float s = float(i) / 3.0 - 1.0, h = fract(vAge.y * 7.31 + float(i) * 0.417), up = 0.55 + 0.45 * h, x = s * (0.55 + 0.4 * fract(h * 5.3)); vec2 q = vec2(x * t, 3.4 * up * t * (1.0 - t)), v = normalize(vec2(x, 3.4 * up * (1.0 - 2.0 * t)) + 1e-4), e = p - q;
    a += smoothstep(0.085, 0.02, length(vec2(dot(e, vec2(-v.y, v.x)) * 1.7, dot(e, v) * 0.75)) * (1.0 + h)) * (0.6 + 0.4 * h);
  }
  a += 0.45 * smoothstep(0.55, 0.0, length(p * vec2(1.0, 1.4) - vec2(0.0, 0.12))) * (1.0 - t) * (1.0 - t);
  a = min(a, 1.0) * vShade.a * unhidden(gl_FragCoord.z); if (a < 0.003) discard; outColor = vec4(vShade.rgb * a, a);
}