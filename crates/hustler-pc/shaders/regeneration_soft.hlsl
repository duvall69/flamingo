// The passes around AMD's Ray Regeneration of distant shadows and indirect light (src/render/regeneration/soft.rs), each for either:
//   dxc -T cs_6_0 -E soft_prepare|soft_apply -D WATER=0 -D LIGHT=0 -D STRIDE=2u -Fo regeneration_soft_<prepare|apply>.dxil regeneration_soft.hlsl
//   dxc -T cs_6_0 -E soft_prepare|soft_apply -D WATER=0 -D LIGHT=1 -D STRIDE=4u -Fo regeneration_soft_<prepare|apply>_light.dxil regeneration_soft.hlsl
// From VODKA's crates/larp-gpu/src/rr/rayregen_soft.rs (GPL-3.0-or-later).
#include "regeneration.hlsl"

float3 at_pixel(uint2 pixel) {
    return linear_depth(pixel) * toward(((float2)pixel + 0.5) / (float2)size);
}

// The way the surface faces, by the depths around: of the two sides the one it goes on to.
float3 facing(uint2 pixel, float3 position) {
    int2 p = (int2)pixel;
    int2 last = (int2)size - 1;
    float3 l = position - at_pixel((uint2)max(p - int2(1, 0), 0));
    float3 r = at_pixel((uint2)min(p + int2(1, 0), last)) - position;
    float3 u = position - at_pixel((uint2)max(p - int2(0, 1), 0));
    float3 d = at_pixel((uint2)min(p + int2(0, 1), last)) - position;
    float3 x = p.x == 0 || (p.x != last.x && dot(r, r) < dot(l, l)) ? r : l;
    float3 y = p.y == 0 || (p.y != last.y && dot(d, d) < dot(u, u)) ? d : u;
    float3 n = cross(x, y);
    float len = dot(n, n);
    if (!(len > 0.0) || !isfinite(len)) {
        return -normalize(position);
    }
    n *= rsqrt(len);
    return dot(n, position) > 0.0 ? -n : n;
}

// Whether the title draws at the size the denoiser was made for, as its constants say.
bool same_picture() {
    return all(abs(camera_words[4].yz - (float2)size) < 0.5);
}

float of_light() {
    return exposure > 0.0 && isfinite(exposure) ? exposure : 1.0;
}

[numthreads(8, 8, 1)]
void soft_prepare(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= inner)) {
        return;
    }
    uint2 pixel = min(id.xy * STRIDE, size - 1u);
    float2 uv = ((float2)pixel + 0.5) / (float2)size;
    float z = linear_depth(pixel);
    float3 position = z * toward(uv);
    float2 motion = motion_in[pixel] * float2(camera_words[4].w, camera_words[5].x);
    motion = all(isfinite(motion)) ? clamp(motion, -4.0, 4.0) : float2(0.0, 0.0);
    float before = dot(position + moved, back_before);
    out1[id.xy] = z;
    out0[id.xy] = float4(motion, clamp(before - z, -65000.0, 65000.0), 0.0);
#if LIGHT
    out2[id.xy] = float4(octahedral(oct24(normals_in[pixel].rgb)), 1.0, 0.0);
    // The light alone is cleaned: whatever it falls on sends the same part of it on.
    out3[id.xy] = float4(0.7071, 0.7071, 0.7071, 0.0);
    out4[id.xy] = float4(min(unpacked(out5[pixel]) * of_light(), 65000.0), 65000.0);
#else
    out2[id.xy] = float4(octahedral(facing(pixel, position)), 1.0, 0.0);
    // The title stores the root of what is seen of the light.
    float seen = (float)(out5[id.xy] & 255u) / 255.0;
    out4[id.xy] = float4(seen * seen, 0.0, 0.0, 0.0);
#endif
}

[numthreads(8, 8, 1)]
void soft_apply(uint3 id : SV_DispatchThreadID) {
    bool counted = (flags & 1u) != 0u;
    if (counted && all(id.xy == 0u)) {
        counts.InterlockedAdd(4, 1u);
    }
    if (!same_picture()) {
        return;
    }
#if LIGHT
    if (any(id.xy >= size) || depth_in[id.xy] == 0.0) {
        return;
    }
    float3 position = at_pixel(id.xy);
    float3 n = oct24(normals_in[id.xy].rgb);
    float2 part = (float2)(id.xy % STRIDE) / (float)STRIDE;
    float3 sum = float3(0.0, 0.0, 0.0);
    float mass = 0.0;
    for (uint i = 0; i < 4; i++) {
        uint2 corner = uint2(i & 1u, i >> 1);
        float2 near = lerp(1.0 - part, part, (float2)corner);
        uint2 texel = min(id.xy / STRIDE + corner, inner - 1u);
        uint2 from = min(texel * STRIDE, size - 1u);
        float3 c = raw_in[texel].rgb;
        if (near.x * near.y == 0.0 || !all(isfinite(c)) || any(c < 0.0)) {
            continue;
        }
        float3 there = hit_in[texel] * toward(((float2)from + 0.5) / (float2)size);
        float off = abs(dot(n, there - position)) / max(length(position), 1e-3);
        float w = near.x * near.y * saturate(1.0 - off * 100.0) * smoothstep(0.9, 1.0, dot(n, from_octahedral(surface_in[texel].xy)));
        sum += c * w;
        mass += w;
    }
    // Where none of them lies on this surface the title's own stays.
    if (!(mass > 0.0)) {
        return;
    }
    float3 c = lerp(unpacked(out5[id.xy]), sum / mass / of_light(), min(1.0, mass * 4.0));
    if (!all(isfinite(c))) {
        return;
    }
    out5[id.xy] = rgb9e5(c);
#else
    if (any(id.xy >= inner)) {
        return;
    }
    // Four bits of age: none where the title traced nothing.
    uint mask = out5[id.xy];
    float clean = raw_in[id.xy].r;
    if ((mask & 0xf00u) == 0u || !isfinite(clean)) {
        return;
    }
    // Not past what the rays around it found, so that a shadow that went leaves nothing behind. Each
    // block of four pixels has one ray: the pixels next to it know only two to four rays, which in a
    // soft edge often agree by chance, and the edge then flickered.
    float low = 1.0, high = 0.0;
    for (int y = -2; y <= 2; y++) {
        for (int x = -2; x <= 2; x++) {
            float seen = hit_in[clamp((int2)id.xy + int2(x, y) * 2, int2(0, 0), (int2)inner - 1)];
            low = min(low, seen);
            high = max(high, seen);
        }
    }
    clean = clamp(clean, max(low - 0.2, 0.0), min(high + 0.2, 1.0));
    out5[id.xy] = (mask & 0xff00u) | (uint)round(sqrt(clean) * 255.0);
#endif
    if (counted) {
        counts.InterlockedAdd(0, 1u);
    }
}
