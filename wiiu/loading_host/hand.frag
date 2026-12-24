#version 330
uniform sampler2D uAtlas;
uniform vec4 uFogColor;
uniform vec4 uFogRanges;
in vec2 vUv;
in vec4 vColor;
in vec2 vFogDistance;
#ifdef HORIZON_MODEL_OVERLAYS
in vec4 vLight;
in float vMaterial;
in vec3 vShade;
uniform vec4 uHurtOverlay;
#else
in vec4 vShade;
#endif
out vec4 fragColor;

float linearFog(float distance, float start, float end) {
    if (distance <= start) return 0.0;
    if (distance >= end) return 1.0;
    return (distance - start) / (end - start);
}

void main() {
#ifndef HORIZON_MODEL_OVERLAYS
    if (vShade.w > 0.5) {
        fragColor = vec4(0.0);
        return;
    }
#endif
    vec4 color = texture(uAtlas, vUv) * vColor;
    if (color.a < 0.1 || (vShade.z > 0.5 && !gl_FrontFacing)) discard;
    color.rgb *= gl_FrontFacing ? vShade.x : vShade.y;
#ifdef HORIZON_MODEL_OVERLAYS
    if (vMaterial > 0.5) {
        // Match entity.fsh: cardinals, overlay mix, lightmap, then fog.
        float key = vMaterial;
        vec4 overlay = key > 254.5 ? uHurtOverlay : vec4(1.0, 1.0, 1.0, key / 255.0);
        color.rgb = mix(overlay.rgb, color.rgb, overlay.a);
        color *= vLight;
    }
#endif
    float fog = max(linearFog(vFogDistance.x, uFogRanges.x, uFogRanges.y),
                    linearFog(vFogDistance.y, uFogRanges.z, uFogRanges.w));
    fragColor = vec4(mix(color.rgb, uFogColor.rgb, fog * uFogColor.a), color.a);
}