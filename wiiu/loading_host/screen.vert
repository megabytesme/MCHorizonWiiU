#version 400
in vec4 aPosition;
in vec2 aUv;
in vec4 aColor;
out vec2 vUv;
out vec4 vColor;

void main(void) {
    gl_Position = aPosition;
    vUv = aUv;
    vColor = aColor;
}
