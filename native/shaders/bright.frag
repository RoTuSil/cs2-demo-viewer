in vec2 vUv; out vec4 outColor;
uniform sampler2D tScene, tExposure; uniform vec4 uBloom; void main() {
  vec2 px = 1.0 / vec2(textureSize(tScene, 0)); float e = exp2(texelFetch(tExposure, ivec2(0), 0).r); vec3 sum = vec3(0.0);
  for (int i = 0; i < 4; i++) {
    vec3 c = textureLod(tScene, vUv + (vec2(i & 1, i >> 1) * 2.0 - 1.0) * px, 0.0).rgb * e; c /= 1.0 + max(c.r, max(c.g, c.b));
    c /= max(1.0 - max(c.r, max(c.g, c.b)), 1e-3); c *= clamp((dot(c, vec3(0.3, 0.59, 0.11)) * e - uBloom.x) / max(uBloom.y, 1e-4), 0.0, 1.0); sum += c / (1.0 + max(c.r, max(c.g, c.b)));
  }
  sum *= 0.25; outColor = vec4(sum / max(1.0 - max(sum.r, max(sum.g, sum.b)), 1e-3), 1.0); }