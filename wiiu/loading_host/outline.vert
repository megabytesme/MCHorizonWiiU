#version 330
layout(location = 0) in vec4 aClip;
layout(location = 1) in vec2 aFogDistance;
layout(location = 2) in vec4 aColor;
out vec2 vFogDistance;
out vec4 vColor;

void main() {
    gl_Position = aClip;
    vFogDistance = aFogDistance;
    vColor = aColor;
}
