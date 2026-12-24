#version 330

uniform sampler2D uAtlas;
in vec2 vUv;
in vec4 vColor;
out vec4 fragColor;

void main() {
    vec4 color = texture(uAtlas, vUv) * vColor;
    // Stock SDR celestial output is premultiplied and added to the sky.
    fragColor = vec4(color.rgb * color.a, 0.0);
}