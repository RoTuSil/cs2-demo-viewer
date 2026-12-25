in vec4 iPos, iAxis, iFrame, iColor, iShape, iLook; // place and half size; to the right, and whether it belongs to the hands; upwards, and where a gleam is; colour and how much of it; picture, kills and flash; whether it hangs in the glass of a scope
out vec2 vP; out vec3 vEye; flat out vec4 vInk, vShape; flat out vec3 vMore;
void main() {
  vec3 away = cross(iAxis.xyz, iFrame.xyz), p = iPos.xyz + (iAxis.xyz * position.x + iFrame.xyz * position.y) * iPos.w * 1.5, e = (cameraPosition - iPos.xyz) / iPos.w;
  vP = position.xy * 1.5; vEye = vec3(dot(e, iAxis.xyz), dot(e, iFrame.xyz), dot(e, away)); vInk = iColor; vShape = iShape; vMore = vec3(iFrame.w, iAxis.w, iLook.x);
  if (iAxis.w > 0.5) { gl_Position = uViewProjection * viewMatrix * vec4(p, 1.0); gl_Position.z = gl_Position.z * 0.02 - gl_Position.w * 0.98; } else gl_Position = projectionMatrix * viewMatrix * vec4(p, 1.0);
}
