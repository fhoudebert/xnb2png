@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;

struct Varying {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

struct Tint {
    // Alpha nul : pas de recoloration.
    character: vec4<f32>,
    level: vec4<f32>,
}

@group(1) @binding(0) var<uniform> tint: Tint;

// Réglages de ScreenManager.cs.
const TARGET: vec3<f32> = vec3<f32>(64.0 / 255.0, 87.0 / 255.0, 53.0 / 255.0);
const TARGET_TOLERANCE: f32 = 0.05;
const IGNORE_TOLERANCE: f32 = 0.15;

@vertex
fn vertex(@location(0) position: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>) -> Varying {
    return Varying(vec4<f32>(position, 0.0, 1.0), uv, color);
}

@fragment
fn fragment(input: Varying) -> @location(0) vec4<f32> {
    // Traduction du ps_2_0 de CharacterShader.xnb, sans les fissures ni la couleur de sommet.
    let c = textureSample(image, filtering, input.uv);
    let distance = abs(c.rgb - TARGET);
    if (tint.character.a > 0.0 && all(distance <= vec3<f32>(TARGET_TOLERANCE))) {
        return (c - vec4<f32>(TARGET, 1.0) + tint.character) * input.color.a;
    }
    // Les pixels gris (traits) prennent la couleur du niveau.
    if (all(abs(c.rgb - c.gbr) < vec3<f32>(IGNORE_TOLERANCE))) {
        return c * input.color * tint.level;
    }
    return c * input.color;
}
