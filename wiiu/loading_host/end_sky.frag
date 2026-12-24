#version 330

uniform sampler2D uAtlas;
uniform vec4 uSprite;
uniform vec4 uLimits;
in vec2 vTile;
out vec4 fragColor;

void main() {
    vec2 uv = mix(uSprite.xy, uSprite.zw, fract(vTile));
    vec4 color = texture(uAtlas, clamp(uv, uLimits.xy, uLimits.zw));
    fragColor = vec4(color.rgb * (40.0 / 255.0) * color.a, 0.0);
}
