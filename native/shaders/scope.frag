in vec2 vP; in vec3 vAt; in vec4 vClip; out vec4 outColor;
uniform sampler2D tPicture; uniform vec4 uMiddle; uniform vec3 uRight, uUp, uAhead; uniform vec3 uLook; // how wide the picture is when seen from the eye (a tangent), how blurred the lines are, whether there is a dot in place of lines
uniform vec3 uEye; // whose eye looks through it: a camera on the chest sees the glass from the side, and what the shooter sees in it
uniform vec3 uDot; uniform vec2 uThrough; // its colour; for a glass that only shows what is behind it: from places on the screen to places in the picture
void main() {
  float r = length(vP); if (r > 1.0) discard;
  // What a scope shows lies far away: where it is seen depends on the direction, not on the place on the glass.
  vec3 v = vAt - uEye, e = uMiddle.xyz - uEye; vec2 q = vec2(dot(v, uRight), dot(v, uUp)) / max(dot(v, uAhead), 1e-3) / uLook.x;
  // Only the last three millimetres of the glass, which is some 18 to its rim, bend light: what lies further out is pressed together there, with coloured fringes. Within that the picture is true.
  float rim = clamp((r * uMiddle.w - (uMiddle.w - 0.003)) / 0.003, 0.0, 1.0), bend = 0.1 * rim * rim, split = 0.04 * rim;
  vec3 c = vec3(0.0), all = vec3(0.0); float grain = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
  vec2 seen = uThrough.y > 0.0 ? vClip.xy / vClip.w * uThrough : q;
  for (int i = 0; i < 7; i++) { float k = (float(i) + grain) / 7.0; vec3 w = max(1.0 - abs(k - vec3(0.17, 0.5, 0.83)) * 3.0, 0.0); vec2 p = seen * (1.0 + bend + split * (k - 0.5)); c += w * textureLod(tPicture, clamp(p * 0.5 + 0.5, 0.0, 1.0), 0.0).rgb; all += w; }
  c /= max(all, 1e-3); vec2 px = max(fwidth(q), vec2(1e-5));
  if (uLook.z > 0.5) { float d = length(q) * uLook.x * dot(e, uAhead) / uMiddle.w, soft = px.x * uLook.x * dot(e, uAhead) / uMiddle.w; c = mix(c, uDot, 1.0 - smoothstep(0.014 - soft, 0.014 + soft, d)) + uDot * 0.16 * exp(-d * 45.0); }
  else { vec2 wide = px * (0.9 + 5.0 * uLook.y), l = 1.0 - smoothstep(wide * 0.5, wide + px, abs(q)); c *= 1.0 - max(l.x, l.y) * mix(0.96, 0.3, uLook.y); }
  // An eye beside the axis sees the far end of the tube wander, and the dark between both ends.
  vec2 off = vec2(dot(e, uRight), dot(e, uUp)) / uMiddle.w; float s = length(vP + off * 1.6); c *= (1.0 - smoothstep(0.955, 1.0, s)) * (1.0 - 0.25 * smoothstep(0.75, 0.96, s));
  c *= (1.0 - smoothstep(0.98, 0.997, r)) * step(max(abs(q.x), abs(q.y)), 1.0);
  outColor = vec4(c + 0.0015, 0.0);
}
