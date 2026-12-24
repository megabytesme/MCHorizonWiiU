#version 330
uniform sampler2D uForcefield;
uniform vec4 uColor;
in vec2 vUv;
out vec4 oColor;

void main() {
    vec4 sampled = texture(uForcefield, vUv);
    if (sampled.a == 0.0) discard;
    oColor = sampled * uColor;
}
