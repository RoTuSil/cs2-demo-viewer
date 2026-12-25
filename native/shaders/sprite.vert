
in vec3 iPos, iAxis, iFrame; in vec4 iSize, iColor; uniform highp sampler2D tFrames;
out vec2 vP; out vec3 vWorld; flat out vec3 vAt; flat out vec4 vColor, vFullA, vKeptA, vFullB, vKeptB; flat out vec2 vMix;
void main() {
  vP = position.xy; vColor = iColor; vAt = iPos; vMix = vec2(iFrame.z, iSize.w);
  vec3 right = vec3(viewMatrix[0][0], viewMatrix[1][0], viewMatrix[2][0]), up = vec3(viewMatrix[0][1], viewMatrix[1][1], viewMatrix[2][1]);
  vec2 q = position.xy * iSize.xy;
  if (dot(iAxis, iAxis) > 0.0) { up = normalize(iAxis); right = cross(up, cameraPosition - iPos); right = dot(right, right) > 1e-8 ? normalize(right) : vec3(1.0, 0.0, 0.0); }
  else { float s = sin(iSize.z), c = cos(iSize.z); q = vec2(c * q.x - s * q.y, s * q.x + c * q.y); }
  int a = int(iFrame.x + 0.5), b = int(iFrame.y + 0.5);
  vFullA = texelFetch(tFrames, ivec2(0, a), 0); vKeptA = texelFetch(tFrames, ivec2(1, a), 0); vFullB = texelFetch(tFrames, ivec2(0, b), 0); vKeptB = texelFetch(tFrames, ivec2(1, b), 0);
  vWorld = iPos + right * q.x + up * q.y; gl_Position = projectionMatrix * viewMatrix * vec4(vWorld, 1.0);
}