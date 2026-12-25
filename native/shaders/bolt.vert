in vec4 iPos, iAxis, iColor, iShape; in vec3 iFrame, iSize; // both ends with half widths; colour and strength; how far along the picture both ends are, and which picture; the way at both ends
out vec2 vUv; flat out vec4 vColor; flat out float vKind;
void main() {
  bool far = position.y > 0.0; vec4 p = far ? iAxis : iPos; vec3 way = far ? iSize : iFrame, eye = cameraPosition - p.xyz, side = cross(way, eye); side = dot(side, side) > 1e-10 ? normalize(side) : vec3(0.0);
  vUv = vec2(position.x * 0.5 + 0.5, far ? iShape.y : iShape.x); vColor = iColor; vKind = iShape.z;
  gl_Position = projectionMatrix * viewMatrix * vec4(p.xyz + side * position.x * p.w + normalize(eye) * 0.012, 1.0);
}
