#version 330
uniform vec4 uFogColor;
uniform vec4 uFogRanges;
in vec2 vFogDistance;
in vec4 vColor;
out vec4 fragColor;

float linearFog(float distance, float start, float end) {
    if (distance <= start) return 0.0;
    if (distance >= end) return 1.0;
    return (distance - start) / (end - start);
}

void main() {
    float fog = max(linearFog(vFogDistance.x, uFogRanges.x, uFogRanges.y),
                    linearFog(vFogDistance.y, uFogRanges.z, uFogRanges.w));
    fragColor = vec4(mix(vColor.rgb, uFogColor.rgb, fog * uFogColor.a), vColor.a);
}
