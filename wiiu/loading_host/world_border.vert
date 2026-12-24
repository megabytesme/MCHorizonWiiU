#version 330
layout(location = 0) in vec3 aPosition;
layout(location = 1) in vec2 aUv;
uniform vec4 uClipX;
uniform vec4 uClipY;
uniform vec4 uClipZ;
uniform vec4 uClipW;
uniform vec4 uOffset;
out vec2 vUv;

void main() {
    vec4 pos = vec4(aPosition + uOffset.xyz, 1.0);
    gl_Position = vec4(dot(uClipX, pos), dot(uClipY, pos),
                       dot(uClipZ, pos), dot(uClipW, pos));
    vUv = aUv + vec2(uOffset.w);
}
