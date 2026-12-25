
in vec4 aNormal; in vec2 aLight; in vec4 aLayer; uniform vec4 uEdgeSea;
#ifdef FARAWAY
  uniform vec4 uPlace;
#endif
out vec3 vWorld; out vec2 vLight; out vec3 vPaint;
void main() {
  vec3 p = position;
  #ifdef FARAWAY
    p = p * uPlace.w + uPlace.xyz;
  #else
    // The surface is lifted as far as waves can reach; the fragment shader then finds where in between the water stands.
    vec3 d = normalize(p - cameraPosition); vec2 slant = d.xz / max(-d.y, 0.02) * 0.7; float l = length(slant);
    p += aNormal.xyz * uEdgeSea.z * 0.0254; if (l > 1e-4) p.xz -= slant / l * min(l, 20.0) * uEdgeSea.z * 0.0254;
  #endif
  vWorld = p; vLight = aLight; vPaint = aLayer.xyz;
  gl_Position = projectionMatrix * viewMatrix * vec4(p, 1.0);
}