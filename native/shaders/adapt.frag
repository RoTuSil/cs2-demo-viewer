in vec2 vUv; out vec4 outColor;
uniform sampler2D tMeter, tBefore; uniform vec4 uLimits; uniform vec2 uEasy; uniform float uStep; void main() {
  float much = 0.18 / exp2(textureLod(tMeter, vec2(0.5), 6.0).r), want = log2(min(max(uEasy.x > 0.0 ? pow(much, uEasy.x) * uEasy.y : much, uLimits.x), uLimits.y)), was = texelFetch(tBefore, ivec2(0), 0).r;
  outColor = vec4(uStep < 0.0 ? want : was + clamp(want - was, -uLimits.w * uStep, uLimits.z * uStep)); }