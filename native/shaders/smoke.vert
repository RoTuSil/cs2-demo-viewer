
uniform vec3 uLow, uHigh; uniform float uVolume; out vec3 vAt; flat out float vProbe;
void main() { vAt = mix(uLow, uHigh, position + 0.5); vProbe = uVolume; gl_Position = projectionMatrix * viewMatrix * vec4(vAt, 1.0); }