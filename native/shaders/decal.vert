
in vec3 iPos; in vec4 iTurn; in vec4 iLook; out vec2 vUv; flat out vec3 vLayer; out vec3 vWorld; flat out vec3 vT, vB, vN; out float vFar;
vec3 turn(vec4 q, vec3 v) { return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v); }
void main() {
  vUv = position.xy * 0.5 + 0.5; vLayer = iLook.yzw; vT = turn(iTurn, vec3(1.0, 0.0, 0.0)); vB = turn(iTurn, vec3(0.0, 1.0, 0.0)); vN = turn(iTurn, vec3(0.0, 0.0, 1.0));
  vWorld = iPos + (vT * position.x + vB * position.y) * iLook.x; gl_Position = projectionMatrix * viewMatrix * vec4(vWorld + vN * 0.003, 1.0); vFar = gl_Position.w;
}