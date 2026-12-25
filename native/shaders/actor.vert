
in vec4 aNormal, aTangent, aJoint, aWeight; in vec2 aUv; in vec4 iMark;
#ifdef STICKERS
  in vec2 aPlace; out vec2 vPlace;
#endif
#ifdef DISPLAY
  uniform float uCell[6];
#endif
#ifdef PARTS
  in float aPart;
#endif
#ifdef LIQUID
  uniform vec3 uBottle, uAxis; out float vLevel;
#endif
#ifdef SKINNED
  in float iRow; uniform highp sampler2D tBones;
  mat4 bone(float j) { int x = int(j + 0.5) * 3, y = int(iRow + 0.5); return transpose(mat4(texelFetch(tBones, ivec2(x, y), 0), texelFetch(tBones, ivec2(x + 1, y), 0), texelFetch(tBones, ivec2(x + 2, y), 0), vec4(0.0, 0.0, 0.0, 1.0))); }
  #ifdef FRONT
    // The bare arms of a body are made to be seen from afar: only their last bit turns with the hand, and a mix of matrices makes it thin there, at the wrist of whoever holds a knife by a sixth.
    // Before a camera on the body they turn as those of the first person do, little by little from the elbow on and at the wrist as far as the glove, and stay as thick as they are (dual quaternions).
    uniform vec4 uWrung[2], uElbow[2], uAlong[2]; // for each arm: the bone of the forearm and its two helpers; the elbow at rest and one over the length; the way to the wrist
    vec4 turnOf(mat3 m) {
      vec4 q; float t = m[0][0] + m[1][1] + m[2][2];
      if (t > 0.0) q = vec4(m[1][2] - m[2][1], m[2][0] - m[0][2], m[0][1] - m[1][0], 1.0 + t);
      else if (m[0][0] > m[1][1] && m[0][0] > m[2][2]) q = vec4(1.0 + m[0][0] - m[1][1] - m[2][2], m[0][1] + m[1][0], m[2][0] + m[0][2], m[1][2] - m[2][1]);
      else if (m[1][1] > m[2][2]) q = vec4(m[0][1] + m[1][0], 1.0 + m[1][1] - m[0][0] - m[2][2], m[1][2] + m[2][1], m[2][0] - m[0][2]);
      else q = vec4(m[2][0] + m[0][2], m[1][2] + m[2][1], 1.0 + m[2][2] - m[0][0] - m[1][1], m[0][1] - m[1][0]);
      return normalize(q);
    }
    vec4 times(vec4 a, vec4 b) { return vec4(a.w * b.xyz + b.w * a.xyz + cross(a.xyz, b.xyz), a.w * b.w - dot(a.xyz, b.xyz)); }
    bool one(vec4 l, float j) { l = abs(l - j); return min(min(l.x, l.y), l.z) < 0.5; }
    mat4 kept(mat4 mixed) {
      int side = -1; for (int i = 0; i < 4; i++) if (aWeight[i] > 0.0) { if (one(uWrung[0], aJoint[i])) side = 0; else if (one(uWrung[1], aJoint[i])) side = 1; } if (side < 0) return mixed;
      mat4 rest = mat4(0.0), low = bone(uWrung[side].x), end = bone(uWrung[side].z); float share = 0.0; for (int i = 0; i < 4; i++) { if (aWeight[i] <= 0.0) continue; if (one(uWrung[side], aJoint[i])) share += aWeight[i]; else rest += bone(aJoint[i]) * aWeight[i]; }
      if (determinant(mat3(low)) < 0.9) return mixed; float f = smoothstep(0.05, 0.6, dot(position - uElbow[side].xyz, uAlong[side].xyz) * uElbow[side].w);
      vec4 p = turnOf(mat3(low)), r = turnOf(mat3(end)); if (dot(p, r) < 0.0) r = -r; vec4 q = mix(p, r, f), d = mix(times(vec4(low[3].xyz, 0.0), p), times(vec4(end[3].xyz, 0.0), r), f) * 0.5; float l = length(q); q /= l; d /= l; vec3 at = 2.0 * (q.w * d.xyz - d.w * q.xyz + cross(q.xyz, d.xyz));
      vec3 a = q.xyz * 2.0; float xx = q.x * a.x, yy = q.y * a.y, zz = q.z * a.z, xy = q.x * a.y, xz = q.x * a.z, yz = q.y * a.z, wx = q.w * a.x, wy = q.w * a.y, wz = q.w * a.z;
      return rest + mat4(vec4(1.0 - yy - zz, xy + wz, xz - wy, 0.0), vec4(xy - wz, 1.0 - xx - zz, yz + wx, 0.0), vec4(xz + wy, yz - wx, 1.0 - xx - yy, 0.0), vec4(at, 1.0)) * share;
    }
  #endif
#else
  in mat4 iMatrix;
#endif
invariant gl_Position;
out vec3 vWorld, vNormal, vTangent, vBitangent; out vec2 vUv; out vec4 vMark; flat out float vProbe;
#ifdef WEATHER
  out vec3 vRest, vRestN, vAxisX, vAxisY; // the spot on the model at rest, in metres, and where its axes point now: drops of water stay where they are however it moves
  in vec3 iDamp; flat out vec3 vDamp;
#endif
#ifdef VIEW
  uniform mat4 uViewProjection;
#endif
#ifdef FRONT
  uniform mat4 uViewProjection;
#endif
void main() {
  #ifdef PARTS
    mat4 m = bone(aPart);
  #elif defined(SKINNED)
    mat4 m = bone(aJoint.x) * aWeight.x + bone(aJoint.y) * aWeight.y + bone(aJoint.z) * aWeight.z + bone(aJoint.w) * aWeight.w;
    #ifdef FRONT
      if (iMark.w > 500.0) m = kept(m);
    #endif
  #else
    mat4 m = iMatrix;
  #endif
  vWorld = (m * vec4(position, 1.0)).xyz;
  vNormal = mat3(m) * aNormal.xyz; vTangent = mat3(m) * aTangent.xyz; vBitangent = cross(vNormal, vTangent) * aNormal.w * (determinant(mat3(m)) < 0.0 ? -1.0 : 1.0);
  // The fourth part of the mark carries the light volume; what is left of it is the highlight.
  vProbe = iMark.w - 1.0;
  #ifdef FRONT
    bool front = iMark.w > 500.0; if (front) vProbe -= 512.0;
  #endif
  vUv = aUv; vMark = vec4(iMark.rgb, 0.0);
  #ifdef WEATHER
    vDamp = iDamp; vRest = position * length(mat3(m)[0]); vRestN = aNormal.xyz; vAxisX = normalize(mat3(m)[0]); vAxisY = normalize(mat3(m)[1]);
  #endif
  #ifdef STICKERS
    vPlace = aPlace;
  #endif
  #ifdef LIQUID // height above the surface of what is in the bottle, which stays level however it is held
    vLevel = vWorld.y - (m * vec4(uBottle, 1.0)).y - mix(0.012, 0.076, abs(normalize(mat3(m) * uAxis).y));
  #endif
  #ifdef METER // only the program: the number on the back of a Zeus, one column of its picture for each
    vUv.x += iDamp.x;
  #endif
  #ifdef DISPLAY // the model numbers its six digits in whole steps of U; every digit is one sixteenth of the picture
    float slot = floor(aUv.x);
    vUv.x = aUv.x - slot + (uCell[int(slot) - 1] - (slot - 1.0)) * 0.0625;
  #endif
  #ifdef VIEW
    gl_Position = uViewProjection * viewMatrix * vec4(vWorld, 1.0);
    gl_Position.z = gl_Position.z * 0.02 - gl_Position.w * 0.98; // always in front of the map
  #else
    gl_Position = projectionMatrix * viewMatrix * vec4(vWorld, 1.0);
    #ifdef FRONT // only the program: the body one looks out of, which no wall may cut
      if (front) { gl_Position = uViewProjection * viewMatrix * vec4(vWorld, 1.0); gl_Position.z = gl_Position.z * 0.02 - gl_Position.w * 0.98; }
    #endif
  #endif
}