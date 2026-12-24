#version 330
in vec4 vColor;
out vec4 fragColor;

void main() {
    // The shared bolt uses an unlit white atlas texel and ignores distance fog.
    fragColor = vColor;
}
