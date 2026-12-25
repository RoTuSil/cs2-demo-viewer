
in vec2 vP; in vec4 vShade; flat in vec2 vWay; out vec4 outColor; uniform highp sampler2D tDepth, tSmokeFar; uniform sampler2D tScene; uniform vec4 uFall; uniform vec2 uPlanes;
/** How much of something at the distance of this pixel is still to be seen: smoke in front of it hides it. */
float unhidden(float z) { vec2 s = textureLod(tSmokeFar, gl_FragCoord.xy / vec2(textureSize(tDepth, 0)), 0.0).rg; if (s.y < 0.004) return 1.0; float d = uPlanes.x * uPlanes.y / (uPlanes.y - z * (uPlanes.y - uPlanes.x)), m = s.x / s.y; return 1.0 - s.y * smoothstep(m - 0.6, m + 0.4, d); }
void main() {
  if (gl_FragCoord.z > texelFetch(tDepth, ivec2(gl_FragCoord.xy), 0).r) discard;
  float a = smoothstep(1.0, 0.25, length(vP));
  if (uFall.w < 0.5) { // drops wobble as they fall, and glitter unevenly along their way
    float e = abs(vP.y) * (1.0 + vWay.x * 0.5) - vWay.x * 0.5; a = (1.0 - vP.x * vP.x) * smoothstep(1.0, 0.0, max(e, 0.0)) * smoothstep(1.0, 0.55, abs(vP.y)) * (0.78 + 0.22 * sin(vP.y * 7.0 + vWay.y));
    // A drop shows the sky, so in front of the sky it hardly shows at all.
    a *= 1.0 - 0.85 * smoothstep(0.12, 0.42, dot(texelFetch(tScene, ivec2(gl_FragCoord.xy), 0).rgb, vec3(0.333)) / max(dot(vShade.rgb, vec3(0.333)), 1e-4));
  }
  a *= vShade.a * unhidden(gl_FragCoord.z); outColor = vec4(vShade.rgb * a, a);
}