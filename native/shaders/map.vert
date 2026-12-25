
in vec4 aNormal; in vec4 aTangent; in vec2 aUv, aUv2; in vec2 aLight; in vec4 aColor, aLayer, aTint;
uniform vec4 uUv; uniform vec2 uScroll; uniform float uTime, uSway;
#ifdef WAYS
  // Only the program: where things are now that have been pushed, opened or broken. The first of them says that nothing has moved.
  layout(std430, binding = 3) readonly buffer Ways { mat4 uWays[]; };
#endif
#ifdef STREWN
  flat out float vFade;
#endif
#ifdef FARAWAY
  uniform vec4 uPlace;
#endif
invariant gl_Position;
out vec3 vWorld, vNormal, vTangent, vBitangent; out vec2 vUv, vLight; out vec4 vColor, vLayer, vUvs; flat out vec3 vTint;
void main() {
  vec3 p = position;
  #ifdef FARAWAY
    p = p * uPlace.w + uPlace.xyz;
  #endif
  #ifdef SWAY
    // Painted on the model: how far each part moves in the wind. Roots stay where they are.
    p.xz += aLayer.x * uSway * 0.35 * vec2(sin(uTime * 1.1 + p.x * 0.4 + p.z * 0.3), cos(uTime * 0.9 + p.z * 0.4));
  #endif
  vWorld = p;
  vNormal = aNormal.xyz; vTangent = aTangent.xyz;
  #ifdef WAYS
    if (gl_BaseInstance > 0) { mat4 m = uWays[gl_BaseInstance]; p = (m * vec4(p, 1.0)).xyz; vWorld = p; vNormal = normalize(mat3(m) * vNormal); vTangent = normalize(mat3(m) * vTangent); }
  #endif
  vBitangent = cross(vNormal, vTangent) * aNormal.w;
  vUv = aUv * uUv.xy + uUv.zw + uScroll * uTime; vLight = aLight; vColor = aColor; vLayer = aLayer; vTint = aTint.rgb * aTint.rgb; vUvs = vec4(aUv, aUv2);
  gl_Position = projectionMatrix * viewMatrix * vec4(p, 1.0);
  #ifdef STREWN
    // Blades of grass and litter fade out where they would be too small to matter: aLight holds the two distances.
    float d = distance(p, cameraPosition) * 0.75 / projectionMatrix[0][0]; vec2 far = max(aLight * 200.0, 0.01);
    vFade = clamp((1.0 / d - 1.0 / far.x) / max(1.0 / far.y - 1.0 / far.x, 1e-5), 0.0, 1.0);
    if (d >= far.x) gl_Position = vec4(0.0, 0.0, 2.0, 1.0);
  #endif
}