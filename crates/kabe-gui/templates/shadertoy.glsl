// This start of a wallpaper is free of copyright (CC0 1.0). Your wallpaper can have the
// licence that you want.

// A shader in the Shadertoy form. Paste the code of a single-pass shader over this one.
// kabe gives it iResolution, iTime, iTimeDelta, iFrame and iMouse.

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;
    // Ten turns in the hour: no jump when the time starts again.
    float wave = 0.5 + 0.5 * sin(6.28318531 * (uv.x + iTime / 360.0));
    vec3 ground = vec3(0.102, 0.106, 0.149);
    vec3 light = vec3(0.478, 0.635, 0.969);
    fragColor = vec4(mix(ground, light, 0.35 * wave * uv.y), 1.0);
}
