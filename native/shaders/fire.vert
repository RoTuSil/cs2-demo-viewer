
in vec3 iPos; in vec4 iShape, iColor; in vec3 iFrame; uniform highp sampler2D tFrames;
out vec2 vP; out vec4 vColor; flat out vec4 vFullA, vKeptA, vFullB, vKeptB; flat out float vMix, vKind; out float vFar;
void main() {
  vP = position.xy; vColor = iColor; vKind = iShape.w; vMix = iFrame.z;
  vec3 right = vec3(viewMatrix[0][0], viewMatrix[1][0], viewMatrix[2][0]), up = vec3(viewMatrix[0][1], viewMatrix[1][1], viewMatrix[2][1]);
  float s = sin(iShape.z), c = cos(iShape.z); vec2 q = vec2(position.x * iShape.x, position.y * iShape.y); q = vec2(c * q.x - s * q.y, s * q.x + c * q.y);
  if (vKind < 0.5 || vKind > 5.5) up = normalize(mix(vec3(0.0, 1.0, 0.0), up, 0.35)); // flames stand upright
  if (vKind == 1.0 || vKind == 4.0 || vKind == 5.0) { right = vec3(1.0, 0.0, 0.0); up = vec3(0.0, 0.0, 1.0); } // on the ground
  if (vKind == 0.0 || vKind == 3.0 || vKind > 4.5) { int a = int(iFrame.x + 0.5), b = int(iFrame.y + 0.5); vFullA = texelFetch(tFrames, ivec2(0, a), 0); vKeptA = texelFetch(tFrames, ivec2(1, a), 0); vFullB = texelFetch(tFrames, ivec2(0, b), 0); vKeptB = texelFetch(tFrames, ivec2(1, b), 0); }
  gl_Position = projectionMatrix * viewMatrix * vec4(iPos + right * q.x + up * q.y, 1.0); vFar = gl_Position.w;
}