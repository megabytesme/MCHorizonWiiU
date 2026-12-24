#version 330

in vec4 aClip;
in vec2 aUv;
in vec4 aColor;
out vec2 vUv;
out vec4 vColor;

void main() {
    gl_Position = aClip;
    vUv = aUv;
    vColor = aColor;
}