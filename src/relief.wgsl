// Effets de l'écran d'accueil, traduits des ps_2_0 du jeu : Bumpmapping, BloomExtract, GaussianBlur et BloomCombine.
@group(0) @binding(0) var first: texture_2d<f32>;
@group(0) @binding(1) var second: texture_2d<f32>;
@group(0) @binding(2) var filtering: sampler;

struct Look {
    size: vec2<f32>,
    // Lumière, en pixels : elle flotte 900 pixels devant le mur.
    light: vec2<f32>,
    // Un texel, dans le sens du flou.
    along: vec2<f32>,
    spare: vec2<f32>,
}

@group(0) @binding(3) var<uniform> look: Look;

struct Varying {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> Varying {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Varying(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

@fragment
fn relief(input: Varying) -> @location(0) vec4<f32> {
    let c = textureSample(first, filtering, input.uv);
    let n = textureSample(second, filtering, input.uv).xyz * 2.0 - 1.0;
    let l = normalize(vec3<f32>(look.light - input.uv * look.size, 900.0));
    let d = clamp(dot(n, l), 0.0, 0.7);
    let shine = min(d, pow(clamp(normalize(2.0 * d * n - l).z, 0.0, 1.0), 10.0));
    return vec4<f32>(c.rgb * vec3<f32>(1.0, 0.95, 0.7) * (d + 0.3 * shine), c.a);
}

// BloomSettings « Main » : seuil 0,2, flou 2, halo 0,7 et saturation 1,25, fond 1 et saturation 0,75.
@fragment
fn extract(input: Varying) -> @location(0) vec4<f32> {
    return clamp((textureSample(first, filtering, input.uv) - 0.2) / 0.8, vec4<f32>(0.0), vec4<f32>(1.0));
}

@fragment
fn blur(input: Varying) -> @location(0) vec4<f32> {
    var sum = textureSample(first, filtering, input.uv);
    var total = 1.0;
    for (var i = 0; i < 7; i++) {
        let n = f32(i + 1);
        let weight = exp(-n * n / 8.0);
        let offset = look.along * (f32(i) * 2.0 + 1.5);
        sum += (textureSample(first, filtering, input.uv + offset) + textureSample(first, filtering, input.uv - offset)) * weight;
        total += 2.0 * weight;
    }
    return sum / total;
}

fn saturate_by(c: vec4<f32>, amount: f32) -> vec4<f32> {
    return mix(vec4<f32>(dot(c.rgb, vec3<f32>(0.3, 0.59, 0.11))), c, amount);
}

@fragment
fn combine(input: Varying) -> @location(0) vec4<f32> {
    let base = saturate_by(textureSample(second, filtering, input.uv), 0.75);
    let bloom = saturate_by(textureSample(first, filtering, input.uv), 1.25) * 0.7;
    return vec4<f32>((base * (1.0 - clamp(bloom, vec4<f32>(0.0), vec4<f32>(1.0))) + bloom).rgb, 1.0);
}
