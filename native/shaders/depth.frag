
in vec2 vUv; uniform sampler2D tColor; uniform float uCut; out vec4 outColor;
#ifdef STREWN
  flat in float vFade;
#endif
void main() {
  #ifdef STREWN
    if (vFade < 1.0 && fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) >= vFade) discard;
  #endif
  #ifdef MASK
    if (texture(tColor, vUv).a < uCut) discard;
  #endif
  outColor = vec4(1.0);
}