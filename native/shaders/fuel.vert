
in vec3 iPos; out vec3 vWorld, vWhen; out float vFar;
void main() { vWorld = position; vWhen = iPos; gl_Position = projectionMatrix * viewMatrix * vec4(position + vec3(0.0, 0.012, 0.0), 1.0); gl_Position.z -= 0.0004 * gl_Position.w; vFar = gl_Position.w; }