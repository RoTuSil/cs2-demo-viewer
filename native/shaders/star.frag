flat in vec4 vAt, vHalf; flat in float vLight; out vec4 outColor;
uniform sampler2D tScene, tDepth, tExposure;
// The light of one lamp alone, as it is in the picture: whatever is not in its place, or does not shine, stays dark.
void main() {
  vec2 size = vec2(textureSize(tScene, 0)); ivec2 at = ivec2(gl_FragCoord.xy) * 2; vec3 sum = vec3(0.0); mat3 turn = transpose(mat3(viewMatrix));
  for (int i = 0; i < 4; i++) {
    ivec2 q = min(at + ivec2(i & 1, i >> 1), ivec2(size) - 1); float d = texelFetch(tDepth, q, 0).r; vec2 ndc = (vec2(q) + 0.5) / size * 2.0 - 1.0; vec3 c = max(texelFetch(tScene, q, 0).rgb, 0.0) * vLight; float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
    if (vAt.w > 0.5) { if (d < 0.99999) continue; vec3 way = normalize(turn * vec3(ndc / vec2(projectionMatrix[0][0], projectionMatrix[1][1]), -1.0)); sum += vec3(1.0, 0.94, 0.84) * 24.0 * smoothstep(0.075, 0.045, acos(min(dot(way, vAt.xyz), 1.0))) * smoothstep(1.7, 2.6, l); continue; } // the sun is where the sky has it, which is not quite where the light comes from
    float w = projectionMatrix[3][2] / (d * 2.0 - 1.0 + projectionMatrix[2][2]); vec3 p = cameraPosition + turn * vec3(ndc / vec2(projectionMatrix[0][0], projectionMatrix[1][1]) * w, -w);
    if (any(greaterThan(abs(p - vAt.xyz), vHalf.xyz + 0.03 + 0.003 * w))) continue; sum += c * min(1.0, 16.0 / max(l, 1e-3)) * smoothstep(1.0, 2.6, l);
  }
  outColor = vec4(sum * 0.25 * vHalf.w, 1.0);
}
