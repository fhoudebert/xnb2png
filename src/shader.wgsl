@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;

struct Varying {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) mode: u32,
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
fn vertex(@location(0) position: vec2<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>, @location(3) mode: u32) -> Varying {
    return Varying(vec4<f32>(position, 0.0, 1.0), uv, color, mode);
}

@fragment
fn fragment(input: Varying) -> @location(0) vec4<f32> {
    let c = textureSample(image, filtering, input.uv);
    if (input.mode == 3u) {
        return vec4<f32>(pow(c.rgb, vec3<f32>(input.color.a)) * input.color.rgb, 1.0);
    }
    // HudShader : LevelColor vaut trois fois la couleur du niveau (Engine.cs).
    if (input.mode == 4u) {
        let flat_gray = all(abs(c.rgb - c.gbr) < vec3<f32>(IGNORE_TOLERANCE));
        let level = select(vec3<f32>(1.0), tint.level.rgb * 3.0, flat_gray);
        return c * input.color * vec4<f32>(level, 1.0);
    }
    // SpriteBatch seul.
    if (input.mode == 2u) {
        return c * input.color;
    }
    // Traduction des ps_2_0 de CharacterShader et GameObjectShader (sans les fissures).
    let target_match = all(abs(c.rgb - TARGET) <= vec3<f32>(TARGET_TOLERANCE));
    let gray = all(abs(c.rgb - c.gbr) < vec3<f32>(IGNORE_TOLERANCE));
    if (input.mode == 1u) {
        if (target_match) {
            return (c - vec4<f32>(TARGET, 1.0) + vec4<f32>(input.color.rgb, 1.0)) * input.color.a;
        }
        if (gray) {
            return c * tint.level * input.color.a;
        }
        return c * input.color.a;
    }
    if (tint.character.a > 0.0 && target_match) {
        return (c - vec4<f32>(TARGET, 1.0) + tint.character) * input.color.a;
    }
    if (gray) {
        return c * input.color * tint.level;
    }
    return c * input.color;
}
