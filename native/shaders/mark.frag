in vec2 vP; in vec3 vEye; flat in vec4 vInk, vShape; flat in vec3 vMore; out vec4 outColor;
precision highp sampler2DArray; uniform sampler2DArray tIcons; uniform sampler2D tDepth, tExposure;
// How far within the drawing a point is, below zero outside. The picture reaches from -1 to 1.
float icon(vec2 p) { vec2 q = clamp(p, -1.0, 1.0); return (texture(tIcons, vec3(q * vec2(0.5, -0.5) + 0.5, vShape.x)).r - 0.5) * 0.5 - length(p - q); }
// Five notches below it, one for each kill of the round.
float notch(vec2 p, float i) { vec2 q = abs(p - vec2((i - 2.0) * 0.29, -1.10)); q.x -= 0.0; vec2 b = q - vec2(0.112, 0.055) + 0.03; return 0.03 - length(max(b, 0.0)) - min(max(b.x, b.y), 0.0); }
float lit(vec2 p) { float d = -9.0; for (float i = 0.0; i < vShape.y; i++) d = max(d, notch(p, i)); return d; }
float shape(vec2 p) { return max(icon(p), lit(p)); }
void main() {
  const float THICK = 0.2; vec2 lean = (vP - vEye.xy) / max(abs(vEye.z), 0.05) * sign(vEye.z); lean = clamp(lean, -4.0, 4.0);
  float wide = max(length(dFdx(vP)), length(dFdy(vP))) * 0.75, d = shape(vP), face = smoothstep(-wide, wide, d), k = 1.0 / exp2(texelFetch(tExposure, ivec2(0), 0).r);
  // It is as thick as a badge: what lies behind its face shows at the sides.
  float wall = 0.0, deep = 0.0; for (int i = 1; i <= 14; i++) { float z = float(i) / 14.0, c = smoothstep(-wide, wide, shape(vP + lean * z * THICK)); if (c > wall) { deep += (c - wall) * z; wall = c; } }
  vec2 e = vec2(0.012, 0.0), g = vec2(shape(vP + e.xy) - shape(vP - e.xy), shape(vP + e.yx) - shape(vP - e.yx)); g /= max(length(g), 1e-4);
  // Its edge is cut at an angle and catches the light from above.
  float edge = 1.0 - smoothstep(0.0, 0.062, d), light = dot(-g, normalize(vec2(-0.45, 0.9))); 
  vec3 ink = vInk.rgb, c = ink * (0.80 + 0.20 * smoothstep(-0.9, 0.8, vP.y)); c = mix(c, light > 0.0 ? mix(ink, vec3(1.0), 0.55) * (1.0 + 0.5 * light) : ink * (0.62 + 0.3 * (1.0 + light)), edge * abs(light) * 0.9);
  float gleam = (vP.x + vP.y * 0.55 - vMore.x) * 4.2; c += mix(ink, vec3(1.0), 0.6) * exp(-gleam * gleam) * 0.9; c += mix(ink, vec3(1.0), 0.25) * vShape.z * 1.8;
  vec3 back = ink * mix(0.30, 0.10, deep);
  // A dark breath around it keeps it apart from bright walls, and a glow in its own colour from dark ones.
  vec2 q = vP + lean * THICK * 1.5; float round_ = shape(q), rest = 0.0; for (float i = vShape.y; i < 5.0; i++) rest = max(rest, smoothstep(-wide, wide, notch(vP, i)));
  float dark = 0.62 * smoothstep(-0.21, 0.02, round_), far = max(-d, 0.0); vec3 glow = ink * (exp(-far * 13.0) * 0.10 + exp(-far * 5.0) * 0.5 * vShape.z);
  vec4 o = vec4(glow, dark); o = mix(o, vec4(vec3(0.05), 0.62), rest * 0.85); o = mix(o, vec4(back, 1.0), wall); o = mix(o, vec4(c, 1.0), face);
  o *= vInk.a * (1.0 - smoothstep(1.36, 1.5, max(abs(vP.x), abs(vP.y))));
  if (vMore.z < 0.5 && gl_FragCoord.z > texelFetch(tDepth, ivec2(gl_FragCoord.xy), 0).r + (vMore.y > 0.5 ? 2e-5 : 0.0)) o *= vMore.y > 0.5 ? 0.25 : 0.5; // whatever is before it lets it shine through faintly
  outColor = vec4(o.rgb * k * 0.9, o.a);
}
