#version 330

in vec2 vFactors;
uniform vec4 uFogColor;
uniform vec4 uColor;
uniform vec4 uSettings;
out vec4 fragColor;

void main() {
    if (uSettings.y > 0.5) {
        fragColor = vec4(uColor.rgb, vFactors.x * uColor.a);
    } else {
        float end = uSettings.x;
        float spherical = vFactors.x >= end ? 1.0 : max(0.0, vFactors.x / end);
        float cylindrical = vFactors.y > end ? 1.0 : 0.0;
        float fog = max(spherical, cylindrical) * uFogColor.a;
        fragColor = vec4(mix(uColor.rgb, uFogColor.rgb, fog), 1.0);
    }
}
