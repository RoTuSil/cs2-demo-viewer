in vec2 vUv; out vec4 outColor;
uniform sampler2D tFrom; uniform vec2 uDir; void main() {
  vec2 px = uDir / vec2(textureSize(tFrom, 0));
  outColor = texture(tFrom, vUv - px * 2.196197) * 0.121596 + texture(tFrom, vUv - px * 0.430063) * 0.529213 + texture(tFrom, vUv + px) * 0.227595 + texture(tFrom, vUv + px * 2.196197) * 0.121596; }