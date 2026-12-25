in vec2 vUv; out vec4 outColor; uniform sampler2D tFrom; uniform vec4 uBent; // the lens: half its angle, the tangent it is taken from, the shape of the picture
// Where the lens puts the light of the lamps: what spreads in the glass is on this side of the bend.
void main() {
  vec2 k = vec2(uBent.z, 1.0), px = 0.5 / vec2(textureSize(tFrom, 0)); vec3 c = vec3(0.0); vec2 each = max(fwidth(vUv), px);
  for (int i = 0; i < 9; i++) {
    vec2 p = ((vUv + (vec2(i % 3, i / 3) - 1.0) * each * 0.34) * 2.0 - 1.0) * k; if (uBent.x > 0.0) { float r = length(p); if (r > 1e-4) p *= tan(min(r * uBent.x, 1.4)) / uBent.y / r; }
    c += texture(tFrom, p / k * 0.5 + 0.5).rgb;
  }
  outColor = vec4(c / 9.0, 1.0);
}
