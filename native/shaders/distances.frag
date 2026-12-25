
out vec4 outColor; uniform highp sampler2DMS tDepths; uniform vec2 uPlanes;
void main() {
  float d = texelFetch(tDepths, min(ivec2(gl_FragCoord.xy) * 2, textureSize(tDepths) - 1), 0).r, n = d * 2.0 - 1.0;
  outColor = vec4(n < -0.96 ? -0.2 / (10.01 - (n + 0.98) / 0.02 * 9.99) : uPlanes.x * uPlanes.y / (uPlanes.y - d * (uPlanes.y - uPlanes.x)), 0.0, 0.0, 1.0);
}