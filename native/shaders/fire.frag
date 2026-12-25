
in vec2 vP; in vec4 vColor; flat in vec4 vFullA, vKeptA, vFullB, vKeptB; flat in float vMix, vKind; in float vFar; uniform sampler2D tFlame, tSmoke; out vec4 outColor;
#ifdef MOVING
uniform highp sampler2D tDistance;
/** Flames fade out where they run into something, instead of being cut off. */
float soft(float deep) { if (uCorner.z <= 0.0) return 1.0; float z = textureLod(tDistance, gl_FragCoord.xy * uCorner.xy, 0.0).r; return z > 0.0 ? clamp((z - vFar) / deep, 0.0, 1.0) : 1.0; }
#else
float soft(float deep) { return 1.0; }
#endif
vec4 frame(sampler2D t, vec4 full, vec4 kept) {
  vec2 uv = mix(full.xy, full.zw, vec2(vP.x, -vP.y) * 0.5 + 0.5), in_ = step(kept.xy, uv) * step(uv, kept.zw);
  return textureLod(t, uv, 0.0) * in_.x * in_.y;
}
#define UP(a, b, c) c = mix(c, b, smoothstep(at, a, x)); at = a;
/** Heat to colour, as the game's particles map it: flames of a molotov, of an incendiary, the edge of both, and what runs over the ground. */
vec3 heat(float x) { float at = 0.0; vec3 c = vec3(0.0); UP(0.0646, vec3(0.50, 0.04, 0.04), c) UP(0.171, vec3(0.65, 0.22, 0.18), c) UP(0.258, vec3(0.82, 0.36, 0.11), c) UP(0.84, vec3(0.82, 0.57, 0.38), c) UP(0.946, vec3(1.0, 0.92, 0.79), c) UP(1.0, vec3(1.0), c) return c; }
vec3 metal(float x) { float at = 0.0; vec3 c = vec3(0.0); UP(0.401, vec3(0.13, 0.80, 0.72), c) UP(0.752, vec3(0.87, 0.78, 0.43), c) UP(1.0, vec3(1.0, 1.0, 0.74), c) return c; }
vec3 rim(float x) { float at = 0.0388; vec3 c = vec3(0.0); UP(0.395, vec3(0.08, 0.08, 0.78), c) UP(0.496, vec3(0.42, 0.04, 0.50), c) UP(0.636, vec3(0.65, 0.22, 0.18), c) UP(0.703, vec3(0.82, 0.36, 0.11), c) UP(0.804, vec3(0.82, 0.57, 0.38), c) UP(0.928, vec3(1.0, 0.92, 0.79), c) return c; }
vec3 creep(float x) { float at = 0.0; vec3 c = vec3(0.0); UP(0.0646, vec3(0.50, 0.04, 0.04), c) UP(0.116, vec3(0.65, 0.22, 0.18), c) UP(0.202, vec3(0.82, 0.50, 0.34), c) UP(0.452, vec3(0.82, 0.57, 0.38), c) UP(0.946, vec3(1.0, 0.92, 0.79), c) return c; }
vec3 pale(vec3 c, float much) { return mix(c, vec3(dot(c, vec3(0.2126, 0.7152, 0.0722))), much); }
void main() {
  float r = length(vP);
  if (vKind < 0.5 || vKind > 4.5) {
    vec4 t = mix(frame(tFlame, vFullA, vKeptA), frame(tFlame, vFullB, vKeptB), vMix); t = max(t, 0.0); float hot = max(t.r, max(t.g, t.b)), a = min(t.a, 1.0), cover = 0.0; vec3 c;
    if (vKind < 0.5) c = pale(mix(t.rgb, heat(hot), 0.5), 0.12);
    else if (vKind < 5.5) { c = pale(creep(hot), 0.15); a *= smoothstep(0.02, 0.3, hot); }
    else if (vKind < 6.5) { hot = hot / (hot + 1.1); float l = 2.4 * hot * hot * hot; c = pow(l * mix(vec3(1.0, 0.58, 0.20), vec3(1.0, 0.90, 0.62), smoothstep(0.25, 0.75, hot)), vec3(1.0 / 2.2)); a = 1.0; cover = 0.2 * min(l, 1.0); } // this film goes far beyond one // orange and the green of the game's gradient make this pale yellow
    else if (vKind < 7.5) { c = vec3(1.0); a = t.r; } // sparks: the picture is a mask
    else if (vKind < 8.5) c = pale(t.rgb, 0.15);
    else if (vKind < 9.5) { hot *= hot; c = pale(mix(t.rgb, rim(hot), 0.6), 0.2); cover = 0.25; }
    else { hot *= hot; c = hot * vec3(1.0, 0.86, 0.60); a *= hot; cover = 0.12; }
    a *= vColor.a * soft(vKind == 5.0 ? 0.05 : 0.3); if (a < 0.002) discard;
    outColor = vec4(pow(c, vec3(2.2)) * vColor.rgb * a, min(a, 1.0) * cover);
  } else if (vKind < 1.5) { float g = pow(max(1.0 - r, 0.0), 2.0); outColor = vec4(pow(vColor.rgb, vec3(2.2)) * vColor.a * g, 0.0); }
  else if (vKind < 2.5) { float g = pow(max(1.0 - r, 0.0), 1.5); outColor = vec4(pow(vColor.rgb, vec3(2.2)) * 5.0 * vColor.a * g, 0.0); }
  else if (vKind < 3.5) { vec4 t = mix(frame(tSmoke, vFullA, vKeptA), frame(tSmoke, vFullB, vKeptB), vMix); outColor = vec4(pow(vColor.rgb, vec3(1.7)), vColor.a * t.a * smoothstep(1.0, 0.6, r) * soft(0.4)); if (outColor.a < 0.004) discard; }
  else { outColor = vec4(pow(vColor.rgb, vec3(1.7)), vColor.a * smoothstep(1.0, 0.25, r)); if (outColor.a < 0.004) discard; }
}