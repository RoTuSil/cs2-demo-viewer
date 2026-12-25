in vec4 iPos, iAxis; // the middle of a lamp, or the way to the sun, and which of both it is; half of its size, and how much of it counts
uniform sampler2D tScene, tDepth, tExposure;
flat out vec4 vAt, vHalf; flat out float vLight;
void main() {
  // Covers the place of the lamp in the picture.
  gl_Position = vec4(0.0, 0.0, 2.0, 1.0); vAt = iPos; vHalf = iAxis; vLight = exp2(texelFetch(tExposure, ivec2(0), 0).r); mat4 m = projectionMatrix * viewMatrix; vec2 lo = vec2(9.0), hi = vec2(-9.0);
  if (iPos.w > 0.5) { vec4 c = m * vec4(cameraPosition + iPos.xyz * 600.0, 1.0); if (c.w <= 0.0) return; vec2 r = vec2(projectionMatrix[0][0], projectionMatrix[1][1]) * 0.08; lo = c.xy / c.w - r; hi = c.xy / c.w + r; }
  else for (int i = 0; i < 8; i++) { vec4 c = m * vec4(iPos.xyz + (iAxis.xyz + 0.03) * (vec3(i & 1, i >> 1 & 1, i >> 2) * 2.0 - 1.0), 1.0); if (c.w < 0.05) { lo = vec2(-1.0); hi = vec2(1.0); break; } lo = min(lo, c.xy / c.w); hi = max(hi, c.xy / c.w); }
  vec2 px = 2.0 / vec2(textureSize(tScene, 0)); gl_Position = vec4(mix(lo - px, hi + px, position.xy * 0.5 + 0.5), 0.0, 1.0);
}
