// Packs a picture into BC7 on the graphics card, in the format's mode 6: colour and alpha of every 4x4 pixels on one line, sixteen steps along it.
layout(location = 0) out uvec4 outBlock;
uniform sampler2D tFrom; uniform float uLevel;
const int W[16] = int[16](0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64);
void put(inout uvec4 o, uint v, int at, int n) { int i = at >> 5, s = at & 31; o[i] |= v << s; if (s + n > 32) o[i + 1] |= v >> (32 - s); }
// Seven bits for each part and one more that all four share.
void round7(vec4 e, out ivec4 q, out int p) {
  ivec4 a = clamp(ivec4(floor(e * 0.5 + 0.5)), 0, 127), b = clamp(ivec4(floor((e - 1.0) * 0.5 + 0.5)), 0, 127);
  vec4 x = e - vec4(a * 2), y = e - vec4(b * 2 + 1);
  if (dot(x, x) <= dot(y, y)) { q = a; p = 0; } else { q = b; p = 1; }
}
void main() {
  int level = int(uLevel); ivec2 at = ivec2(gl_FragCoord.xy) * 4, end = textureSize(tFrom, level) - 1;
  vec4 c[16]; vec4 m = vec4(0.0);
  for (int i = 0; i < 16; i++) { c[i] = texelFetch(tFrom, min(at + ivec2(i & 3, i >> 2), end), level) * 255.0; m += c[i] / 16.0; }
  // The line runs along the greatest spread.
  mat4 s = mat4(0.0); for (int i = 0; i < 16; i++) { vec4 d = c[i] - m; s += outerProduct(d, d); }
  vec4 big = vec4(s[0][0], s[1][1], s[2][2], s[3][3]); vec4 a = s[0];
  if (big.y > big.x && big.y >= big.z && big.y >= big.w) a = s[1]; else if (big.z > big.x && big.z >= big.w) a = s[2]; else if (big.w > big.x) a = s[3];
  for (int k = 0; k < 6; k++) { float l = length(a); if (l < 1e-6) break; a = s * (a / l); }
  float l = length(a); a = l > 1e-6 ? a / l : vec4(0.0);
  float lo = 0.0, hi = 0.0; for (int i = 0; i < 16; i++) { float t = dot(c[i] - m, a); lo = min(lo, t); hi = max(hi, t); }
  vec4 e0 = m + a * lo, e1 = m + a * hi;
  // Moves both ends to where the steps between them fit best.
  for (int k = 0; k < 2; k++) {
    vec4 d = e1 - e0, X = vec4(0.0), Y = vec4(0.0); float n = dot(d, d), A = 0.0, B = 0.0, C = 0.0;
    if (n < 0.5) break;
    for (int i = 0; i < 16; i++) { float w = floor(clamp(dot(c[i] - e0, d) / n, 0.0, 1.0) * 15.0 + 0.5) / 15.0, u = 1.0 - w; A += u * u; B += u * w; C += w * w; X += u * c[i]; Y += w * c[i]; }
    float det = A * C - B * B; if (det < 1e-3) break;
    e0 = clamp((X * C - Y * B) / det, 0.0, 255.0); e1 = clamp((Y * A - X * B) / det, 0.0, 255.0);
  }
  ivec4 q0, q1; int p0, p1; round7(clamp(e0, 0.0, 255.0), q0, p0); round7(clamp(e1, 0.0, 255.0), q1, p1);
  vec4 r = vec4(q0 * 2 + p0), d = vec4(q1 * 2 + p1) - r; float n = dot(d, d); int step_[16];
  for (int i = 0; i < 16; i++) {
    float t = n > 0.0 ? clamp(dot(c[i] - r, d) / n, 0.0, 1.0) * 64.0 : 0.0; int b = int(t * 15.0 / 64.0 + 0.5);
    for (int k = max(b - 1, 0); k <= min(b + 1, 15); k++) if (abs(float(W[k]) - t) < abs(float(W[b]) - t)) b = k;
    step_[i] = b;
  }
  // The first pixel has a bit less and has to lie in the nearer half.
  if (step_[0] > 7) { ivec4 q = q0; q0 = q1; q1 = q; int p = p0; p0 = p1; p1 = p; for (int i = 0; i < 16; i++) step_[i] = 15 - step_[i]; }
  uvec4 o = uvec4(0u); put(o, 64u, 0, 7);
  for (int i = 0; i < 4; i++) { put(o, uint(q0[i]), 7 + 14 * i, 7); put(o, uint(q1[i]), 14 + 14 * i, 7); }
  put(o, uint(p0), 63, 1); put(o, uint(p1), 64, 1); put(o, uint(step_[0]), 65, 3);
  for (int i = 1; i < 16; i++) put(o, uint(step_[i]), 64 + 4 * i, 4);
  outBlock = o;
}
