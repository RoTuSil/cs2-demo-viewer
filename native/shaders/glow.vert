
in vec3 iPos; in vec4 iColor; in vec4 iShape; out vec2 vP; out vec4 vColor; out vec4 vShape; out vec3 vWorld;
void main() {
  vP = position.xy; vColor = iColor; vShape = iShape;
  vec3 right = vec3(viewMatrix[0][0], viewMatrix[1][0], viewMatrix[2][0]), up = vec3(viewMatrix[0][1], viewMatrix[1][1], viewMatrix[2][1]);
  if (iShape.y > 1.5) up = vec3(0.0, 1.0, 0.0);
  vWorld = iPos + (right * position.x + up * position.y) * iShape.x;
  gl_Position = projectionMatrix * viewMatrix * vec4(vWorld, 1.0);
}