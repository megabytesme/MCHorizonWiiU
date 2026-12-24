#version 330
layout(location = 0) in vec3 aPosition;
layout(location = 1) in vec2 aUv;
layout(location = 2) in vec4 aSprite;
uniform vec4 uClipX;
uniform vec4 uClipY;
uniform vec4 uClipZ;
uniform vec4 uClipW;
uniform vec4 uAtlasSize;
out vec2 vUv;
out vec4 vSprite;
out vec2 vFogDistance;

void main() {
    vec4 pos = vec4(aPosition, 1.0);
    gl_Position = vec4(dot(uClipX, pos), dot(uClipY, pos),
                       dot(uClipZ, pos), dot(uClipW, pos));
    vUv = aUv;
    vec4 pixels = floor(aSprite * uAtlasSize.xyxy + vec4(0.5));
    vSprite = vec4(pixels.xy, max(pixels.zw, vec2(1.0)));
    vFogDistance = vec2(length(aPosition), max(length(aPosition.xz), abs(aPosition.y)));
}