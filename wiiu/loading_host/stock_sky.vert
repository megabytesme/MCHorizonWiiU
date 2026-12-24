#version 330

in vec4 aClip;
in vec2 aFactors;
out vec2 vFactors;

void main() {
    gl_Position = aClip;
    vFactors = aFactors;
}
