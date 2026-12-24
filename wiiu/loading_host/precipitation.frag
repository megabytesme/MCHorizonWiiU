#version 330

uniform sampler2D uAtlas;
uniform vec4 uAtlasSize;
uniform vec4 uFogColor;
uniform vec4 uFogRanges;
in vec2 vUv;
flat in vec4 vRect;
in vec4 vColor;
in vec4 vLight;
in vec2 vFogDistance;
out vec4 fragColor;

float linearFog(float distance, float start, float end) {
    if (distance <= start) return 0.0;
    if (distance >= end) return 1.0;
    return (distance - start) / (end - start);
}

void main() {
    vec2 size = uAtlasSize.xy;
    vec2 origin = floor(vRect.xy * size + 0.5);
    vec2 extent = max(floor(vRect.zw * size + 0.5), vec2(1.0));
    vec2 local = min(floor(fract(vUv) * extent), extent - vec2(1.0));
    vec2 atlasUv = (origin + local + 0.5) / size;
    vec4 color = texture(uAtlas, atlasUv) * vColor;
    if (color.a < 0.1) discard;
    color *= vLight;
    float fog = max(linearFog(vFogDistance.x, uFogRanges.x, uFogRanges.y),
                    linearFog(vFogDistance.y, uFogRanges.z, uFogRanges.w));
    fragColor = vec4(mix(color.rgb, uFogColor.rgb, fog * uFogColor.a), color.a);
}
