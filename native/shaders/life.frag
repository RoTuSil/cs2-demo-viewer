
in vec2 vP; in vec4 vShade; flat in vec4 vBit; flat in float vFar; out vec4 outColor; uniform highp sampler2D tDepth, tSmokeFar; uniform vec2 uPlanes; uniform float uTime;
/** How much of something at the distance of this pixel is still to be seen: smoke in front of it hides it. */
float unhidden(float z) { vec2 s = textureLod(tSmokeFar, gl_FragCoord.xy / vec2(textureSize(tDepth, 0)), 0.0).rg; if (s.y < 0.004) return 1.0; float d = uPlanes.x * uPlanes.y / (uPlanes.y - z * (uPlanes.y - uPlanes.x)), m = s.x / s.y; return 1.0 - s.y * smoothstep(m - 0.6, m + 0.4, d); }

float n1(vec2 p) { vec2 i = floor(p), f = p - i; f = f * f * (3.0 - 2.0 * f); vec4 h = fract(sin(vec4(dot(i, vec2(127.1, 311.7)), dot(i + vec2(1.0, 0.0), vec2(127.1, 311.7)), dot(i + vec2(0.0, 1.0), vec2(127.1, 311.7)), dot(i + 1.0, vec2(127.1, 311.7)))) * 43758.5453); return mix(mix(h.x, h.y, f.x), mix(h.z, h.w, f.x), f.y); }
float far(float z) { return uPlanes.x * uPlanes.y / (uPlanes.y - z * (uPlanes.y - uPlanes.x)); }
void main() {
  int kind = int(vBit.x + 0.5); float r = length(vP), z = texelFetch(tDepth, ivec2(gl_FragCoord.xy), 0).r, a; if (kind != 7 && gl_FragCoord.z > z) discard;
  if (kind == 0) a = smoothstep(1.0, 0.1, r);
  else if (kind == 1) { float x = vP.x, half_ = 0.95 * (1.0 - x * x) * (0.75 + 0.25 * x), e = abs(vP.y); a = smoothstep(half_ + 0.08, half_ - 0.08, e); if (a < 0.02) discard; vec3 c = vShade.rgb * (1.0 - 0.35 * smoothstep(0.09, 0.0, e)) * (0.88 + 0.12 * sin((x * 9.0 - e * 12.0))); a *= vShade.a * unhidden(gl_FragCoord.z); outColor = vec4(c * a, a); return; }
  else if (kind == 2) a = pow(max(1.0 - r, 0.0), 1.4) * (0.7 + 0.3 * n1(vP * 6.0 + vBit.y * 90.0));
  else if (kind == 3) a = smoothstep(0.25, 0.0, abs(length((vec2(abs(vP.x), vP.y) - vec2(0.42, 0.1)) * vec2(1.0, 0.8)) - 0.1) - 0.2);
  else if (kind == 4) { a = exp(-r * r * 9.0) + 0.25 * max(1.0 - r, 0.0); outColor = vec4(vShade.rgb * a * vShade.a * unhidden(gl_FragCoord.z), 0.0); return; }
  else if (kind == 5) { float n = n1(vec2(vP.x * 5.0 - uTime * 1.7, vP.y * 2.6) + vBit.yz * 70.0) * 0.6 + n1(vec2(vP.x * 13.0 - uTime * 3.1, vP.y * 6.0) + vBit.zy * 70.0) * 0.4; a = smoothstep(0.35, 0.85, n) * (1.0 - vP.x * vP.x) * smoothstep(1.0, -0.6, vP.y) * smoothstep(0.0, 0.35, far(z) - far(gl_FragCoord.z)); }
  else if (kind == 6) { float x = abs(vP.x), y = vBit.w * (x * 1.6 - x * x * 1.1), body = smoothstep(0.13, 0.05, length(vP * vec2(0.75, 1.0))); a = max(smoothstep(0.10, 0.03, abs(vP.y - y) + x * 0.035) * smoothstep(1.0, 0.85, x), body); }
  else { r = length(vec2(max(abs(vP.x) - max(vBit.y, 0.0), 0.0), vP.y)); a = exp(-r * 6.5) * 0.55 + 0.07 * pow(max(1.0 - r, 0.0), 2.0); a *= smoothstep(1.0, 0.7, r); vec3 c = vShade.rgb * a * vShade.a;
    // The bulb: it shows through the holes of a lamp, between the wires of its cage and below its shade, not through the metal before it.
    if (vBit.y < 0.0 && r < vBit.z && far(z) > vFar + (vBit.y < -0.1 ? 0.3 : 1.1) * vBit.y) { float q = r / vBit.z; c += mix(vShade.rgb, vec3(max(vShade.r, max(vShade.g, vShade.b))), 0.3) * smoothstep(1.0, 0.75, q) * (vBit.y < -0.1 ? 0.55 + 2.6 * exp(-q * q * 6.0) : 4.0); }
    outColor = vec4(c * unhidden(vBit.w), 0.0); return; }
  a *= vShade.a * unhidden(gl_FragCoord.z); if (a < 0.002) discard; outColor = vec4(vShade.rgb * a, a);
}