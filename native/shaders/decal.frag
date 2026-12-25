
in vec2 vUv; flat in vec3 vLayer, vT, vB, vN; in vec3 vWorld; uniform mediump sampler2DArray tColor, tNormal; uniform vec3 uSunDir; out vec4 outColor; in float vFar; uniform vec4 uCorner; uniform highp sampler2D tDistance;
void main() {
  // Past the edge of a wall there is nothing behind a mark that it could be on.
  float slope = fwidth(vFar); if (uCorner.z > 0.0) { float z = textureLod(tDistance, gl_FragCoord.xy * uCorner.xy, 0.0).r; if (z > 0.0 && z - vFar > 0.07 + 0.002 * vFar + 2.5 * slope) discard; }
  vec4 c = texture(tColor, vec3(vUv, vLayer.x)); float a = c.a * vLayer.y; if (a < 0.01) discard;
  vec3 n = texture(tNormal, vec3(vUv, vLayer.x)).rgb * 2.0 - 1.0;
  float relief = 1.0 + clamp(dot(vT * n.x + vB * n.y, uSunDir + vec3(0.0, 0.4, 0.0)) * 0.9, -0.6, 0.6);
  outColor = vec4(mix(vec3(0.5), c.rgb / vLayer.z * 0.5 * relief, a), 1.0);
}