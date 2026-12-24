#version 330
uniform sampler2D uWorld;
in vec2 vUv;
out vec4 fragColor;
void main() {
    fragColor = texture(uWorld, vUv);
}
