// The nearest (or farthest) depth along a short line of a depth picture. Nearest and then farthest, both ways, closes every gap narrower than the line and leaves all else as it is.
uniform sampler2D tFrom; uniform vec4 uStep;
void main() {
  ivec2 at = ivec2(gl_FragCoord.xy), end = textureSize(tFrom, 0) - 1, way = ivec2(uStep.xy); int r = int(uStep.z); float z = texelFetch(tFrom, at, 0).r;
  for (int i = 1; i <= r; i++) { float a = texelFetch(tFrom, clamp(at + way * i, ivec2(0), end), 0).r, b = texelFetch(tFrom, clamp(at - way * i, ivec2(0), end), 0).r; z = uStep.w > 0.0 ? min(z, min(a, b)) : max(z, max(a, b)); }
  gl_FragDepth = z;
}
