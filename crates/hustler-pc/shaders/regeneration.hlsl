// The passes around AMD's Ray Regeneration (src/render/regeneration.rs), each made without and with WATER=1:
//   dxc -T cs_6_0 -E keep|prepare|before|apply -D WATER=0|1 -Fo regeneration_<entry>[_water].dxil regeneration.hlsl
// From VODKA's crates/larp-gpu/src/rr/rayregen.rs (GPL-3.0-or-later).
cbuffer Constants : register(b0) {
    uint2 size;
    uint2 traced;
    float3 right;
    float scale_x;
    float3 up;
    float scale_y;
    float3 back;
    float m22;
    float3 back_before;
    float m32;
    float3 moved;
    float m23;
    float2 jitter;
    uint seed;
    // 1: count what `apply` writes. 2: the plain output is there, 4: the packed one is.
    // 8: t5 of `prepare` has the depth it made for the frame before. 16: its t6 has the title's F0.
    // 32: its t7 has the number of each pixel's material. 64: `apply` counts and writes nothing.
    uint flags;
    // What the denoiser runs at: `size`, or half of it each way.
    uint2 inner;
    uint2 spare;
    float3 right_before;
    float scale_x_before;
    float3 up_before;
    float scale_y_before;
};
cbuffer Exposure : register(b1) {
    float exposure;
};
cbuffer Camera : register(b2) {
    float4 camera_words[6];
};
// The title's own constants of its reflections, which only the card has.
cbuffer Title : register(b3) {
    uint4 title[43];
};
RWByteAddressBuffer counts : register(u15);
Texture2D<float> depth_in : register(t0);
Texture2D<float2> motion_in : register(t1);
Texture2D<float4> normals_in : register(t2);
Texture2D<uint4> mask_in : register(t3);
Texture2D<float4> raw_in : register(t4);
Texture2D<float> hit_in : register(t5);
Texture2D<float4> surface_in : register(t6);
Texture2D<float4> kind_in : register(t7);
RWTexture2D<float4> out0 : register(u0);
RWTexture2D<float> out1 : register(u1);
RWTexture2D<float4> out2 : register(u2);
RWTexture2D<unorm float4> out3 : register(u3);
RWTexture2D<float4> out4 : register(u4);
RWTexture2D<uint> out5 : register(u5);

float3 oct24(float3 rgb) {
    uint3 b = (uint3)round(saturate(rgb) * 255.0);
    uint p = b.x | (b.y << 8) | (b.z << 16);
    float2 e = float2((float)(p & 0xfff), (float)((p >> 12) & 0xfff)) / 2047.5 - 1.0;
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = saturate(-n.z);
    n.x -= n.x >= 0.0 ? t : -t;
    n.y -= n.y >= 0.0 ? t : -t;
    return n * rsqrt(max(dot(n, n), 1e-12));
}

float2 octahedral(float3 n) {
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    float2 e = n.xy;
    if (n.z < 0.0) {
        e = (1.0 - abs(n.yx)) * float2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
    }
    return e * 0.5 + 0.5;
}

float hash(uint2 p, uint s) {
    uint h = p.x * 0x8da6b343u + p.y * 0xd8163841u + s * 0xcb1ab31fu;
    h = (h ^ (h >> 16)) * 0x7feb352du;
    h = (h ^ (h >> 15)) * 0x846ca68bu;
    return (float)((h ^ (h >> 16)) >> 8) / 16777216.0;
}

// Where the title's constants have its two sizes and the two numbers of the frame.
#if WATER
#define SIZE_AT 5
#define TRACED_AT 2
#define FRAME_AT 34
#else
#define SIZE_AT 3
#define TRACED_AT 0
#define FRAME_AT 32
#endif

// Whether the title's sizes are those the denoiser was made for.
bool same_size() {
    return all(abs(asfloat(title[SIZE_AT].xy) - (float2)size) < 0.5) && all(abs(asfloat(title[TRACED_AT].xy) - (float2)traced) < 0.5);
}

bool reflects(uint2 pixel) {
#if WATER
    // Its depth is that of the water alone.
    return depth_in[pixel] > 0.0;
#else
    uint g = mask_in[pixel].g;
    return g != 0u && (g & 4u) == 0u;
#endif
}

float roughness_of(float4 surface) {
#if WATER
    // Six bits of it, as the title's ray prepass reads them. All of them is a texture without.
    uint bits = (uint)round(saturate(surface.a) * 255.0) & 63u;
    return bits == 63u ? 0.1 : (float)bits / 63.0;
#else
    return surface.a;
#endif
}

bool halved() {
    return any(inner != size);
}

// The pixel the title shot a ray of its smaller grid from: one of the block's, by a hash (PCG) of
// the block and two numbers of the frame. Its filter and its resolve both work it out so.
uint2 shot_from(uint2 texel) {
    if (all(traced == size)) {
        return texel;
    }
    uint2 v = texel * (uint2)round((float2)size / (float2)traced);
    uint2 corner = v;
    v = v * 1664525u + 1013904223u;
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v ^= v >> 16;
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v ^= v >> 16;
    return min(corner + ((v + title[FRAME_AT].xy) & 1u), size - 1u);
}

// The pixel that stands for one of the denoiser's: the one its ray is from, or of the four the
// first that reflects.
uint2 stands_for(uint2 texel) {
    if (!halved()) {
        return texel;
    }
    if (all(traced == inner)) {
        uint2 from = shot_from(texel);
        if (reflects(from)) {
            return from;
        }
    }
    for (uint i = 0; i < 4; i++) {
        uint2 pixel = min(texel * 2u + uint2(i & 1u, i >> 1), size - 1u);
        if (reflects(pixel)) {
            return pixel;
        }
    }
    return min(texel * 2u, size - 1u);
}

float linear_depth(uint2 pixel) {
    float divisor = depth_in[pixel] * m23 - m22;
    // Nothing there: past the bounds the denoiser looks at.
    float z = abs(divisor) > 1e-9 ? m32 / divisor : m23 * 1e6;
    return clamp(z, -1e6, 1e6);
}

// Where a point one deep is, seen from the camera: a point of depth z is z times that.
float3 toward(float2 uv) {
    float2 ndc = float2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0) - jitter;
    return ndc.x * m23 / scale_x * right + ndc.y * m23 / scale_y * up + back;
}

// Where a point, seen from this camera, was in the picture before if it stands still.
float2 still_at(float3 position) {
    float3 p = position + moved;
    float z = dot(p, back_before);
    z = abs(z) > 1e-6 ? z : 1e-6;
    float2 ndc = float2(dot(p, right_before) * scale_x_before, dot(p, up_before) * scale_y_before) / (z * m23);
    return float2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
}

// The depth before of what the title says moved by itself: of the four of the last frame's depths
// around where it was, the one nearest `still`, what it would have been standing still. An object
// goes no farther in a frame than that: with none so near, it was hidden.
float depth_before(float2 uv, float still) {
    int2 first = (int2)floor(uv * (float2)inner - 0.5);
    float best = still;
    float off = 3.0;
    for (int i = 0; i < 4; i++) {
        int2 texel = first + int2(i & 1, i >> 1);
        if (any(texel < 0) || any(texel >= (int2)inner)) {
            continue;
        }
        float z = hit_in[texel];
        if (abs(z - still) < off) {
            off = abs(z - still);
            best = z;
        }
    }
    return best;
}

// How much of the light a surface sends on, by its F0: `EnvBRDFApprox2`, as in `convert`.
float3 reflected(float3 f0, float alpha, float nov) {
    nov = saturate(abs(nov));
    float4 x = float4(1.0, nov, nov * nov, nov * nov * nov);
    float4 y = float4(1.0, alpha, alpha * alpha, alpha * alpha * alpha);
    float2x2 m1 = float2x2(0.99044, -1.28514, 1.29678, -0.755907);
    float3x3 m2 = float3x3(1.0, 2.92338, 59.4188, 20.3225, -27.0302, 222.592, 121.563, 626.13, 316.627);
    float2x2 m3 = float2x2(0.0365463, 3.32707, 9.0632, -9.04756);
    float3x3 m4 = float3x3(1.0, 3.59685, -1.36772, 9.04401, -16.3174, 9.22949, 5.56589, 19.7886, -20.2123);
    float bias = dot(mul(m1, x.xy), y.xy) * rcp(dot(mul(m2, x.xyw), y.xyw));
    float scale = dot(mul(m3, x.xy), y.xy) * rcp(dot(mul(m4, x.xzw), y.xyw));
    bias *= saturate(f0.g * 50.0);
    return saturate(f0 * max(0.0, scale) + max(0.0, bias));
}

// The F0 of a pixel's material, stored as x^2 (2 - x^2). Some have it in red alone, as the title's
// own lighting reads them (`CS_GenerateMaterialMasks`, replaced as f0c91b4d2578f5bf): in green and
// blue eyes (21 and 22) have a direction in the iris, and 19 a roughness. Hair (6) has one of its own.
float3 title_f0(uint2 pixel) {
    float3 x2 = surface_in[pixel].rgb * surface_in[pixel].rgb;
    float3 f0 = x2 * (2.0 - x2);
    if ((flags & 32u) != 0u) {
        uint kind = (uint)round(saturate(kind_in[pixel].a) * 255.0) & 31u;
        if (kind == 19u || kind == 21u || kind == 22u) {
            f0 = f0.rrr;
        } else if (kind == 6u) {
            f0 = 0.0464609563 * max(0.5, saturate(21.5234489 * f0.r));
        }
    }
    return f0;
}

float3 from_octahedral(float2 e) {
    e = e * 2.0 - 1.0;
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = saturate(-n.z);
    n.x -= n.x >= 0.0 ? t : -t;
    n.y -= n.y >= 0.0 ? t : -t;
    return normalize(n);
}

// The denoiser's result for a pixel, from the four of its texels around: those on the plane of the
// pixel's own surface that face as it does. In t1, t5 and t6: what `prepare` made of albedo, depth
// and normals. Alpha is 0 where none of them reflects.
float4 spread(uint2 pixel) {
    float2 uv = ((float2)pixel + 0.5) / (float2)size;
    float z = linear_depth(pixel);
    float3 position = z * toward(uv);
    float3 n = oct24(normals_in[pixel].rgb);
    float2 at = ((float2)pixel + 0.5) * 0.5 - 0.5;
    int2 first = (int2)floor(at);
    float2 part = at - (float2)first;
    float4 sum = float4(0.0, 0.0, 0.0, 0.0);
    for (int i = 0; i < 4; i++) {
        int2 texel = clamp(first + int2(i & 1, i >> 1), int2(0, 0), (int2)inner - 1);
        float3 c = raw_in[texel].rgb;
        if (motion_in[texel].x <= 0.0 || !all(isfinite(c))) {
            continue;
        }
        float2 near = float2((i & 1) != 0 ? part.x : 1.0 - part.x, (i >> 1) != 0 ? part.y : 1.0 - part.y);
        float3 there = hit_in[texel] * toward(((float2)stands_for(texel) + 0.5) / (float2)size);
        float off = abs(dot(n, there - position)) / max(abs(z), 1e-3);
        float same = saturate(1.0 - off * 200.0) * pow(saturate(dot(n, from_octahedral(surface_in[texel].xy))), 32.0);
        // A pixel like none of them takes the nearest all the same.
        float w = near.x * near.y * (same + 1e-3);
        sum += float4(c * w, w);
    }
    return sum.a > 0.0 ? float4(sum.rgb / sum.a, 1.0) : float4(0.0, 0.0, 0.0, 0.0);
}

// Where the title shoots a ray from every pixel and the denoiser runs at half: the mean of the
// block's rays from the surface that `pixel`, which reflects, is of.
float4 gathered(uint2 texel, uint2 pixel, float3 position, float3 n, float z) {
    float roughness = roughness_of(normals_in[pixel]);
    float4 sum = float4(0.0, 0.0, 0.0, 0.0);
    float rays = 0.0;
    for (uint i = 0; i < 4; i++) {
        uint2 from = min(texel * 2u + uint2(i & 1u, i >> 1), size - 1u);
        if (!reflects(from)) {
            continue;
        }
        float4 surface = normals_in[from];
        float3 there = linear_depth(from) * toward(((float2)from + 0.5) / (float2)size);
        bool same = dot(n, oct24(surface.rgb)) > 0.95 && abs(roughness_of(surface) - roughness) < 0.1
            && abs(dot(n, there - position)) < 0.005 * max(abs(z), 1e-3);
        if ((same || all(from == pixel)) && raw_in[from].a >= 0.0) {
            sum += raw_in[from];
            rays += 1.0;
        }
    }
    return rays > 0.0 ? sum / rays : float4(0.0, 0.0, 0.0, -1.0);
}

// The title's noisy reflections, with the length of each ray in alpha: less than 0 where there was none.
[numthreads(8, 8, 1)]
void keep(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) {
        return;
    }
    float3 c = raw_in[id.xy].rgb;
#if WATER
    // As its resolve takes them: a ray that hit nothing has a length below 0.
    float hit = hit_in[id.xy];
    hit = hit >= 0.0 ? min(hit, 10000.0) : 10000.0;
    if ((mask_in[id.xy].r & 0x20000000u) != 0u || !any(c)) {
        out0[id.xy] = float4(0.0, 0.0, 0.0, -1.0);
        return;
    }
#else
    float hit = abs(hit_in[id.xy]);
#endif
    c = all(isfinite(c)) ? clamp(c, 0.0, 65000.0) : float3(0.0, 0.0, 0.0);
    out0[id.xy] = float4(c, isfinite(hit) ? min(hit, 65000.0) : 65000.0);
}

[numthreads(8, 8, 1)]
void prepare(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= inner)) {
        return;
    }
    uint2 pixel = stands_for(id.xy);
    float2 uv = ((float2)pixel + 0.5) / (float2)size;
    float z = linear_depth(pixel);
    float3 position = z * toward(uv);
    // The title has no motion of depth: that of what stands still, and of what does not from the
    // depths of the frame before.
    float before = dot(position + moved, back_before);
    float2 still = still_at(position) - (uv - float2(jitter.x, -jitter.y) * 0.5);
#if WATER
    // Nor any motion of its water.
    float2 motion = all(isfinite(still)) ? clamp(still, -4.0, 4.0) : float2(0.0, 0.0);
#else
    float2 motion = motion_in[pixel] * float2(camera_words[4].w, camera_words[5].x);
    motion = all(isfinite(motion)) ? motion : float2(0.0, 0.0);
    float2 own = (motion - still) * (float2)size;
    if ((flags & 8u) != 0u && dot(own, own) > 1.0) {
        before = depth_before(uv + motion, before);
    }
#endif
    out1[id.xy] = z;
    out0[id.xy] = float4(motion, clamp(before - z, -65000.0, 65000.0), 0.0);

    float3 n = oct24(normals_in[pixel].rgb);
    if (!reflects(pixel)) {
        out2[id.xy] = float4(octahedral(n), 1.0, 0.0);
        out3[id.xy] = float4(0.0, 0.0, 0.0, 0.0);
        out4[id.xy] = float4(0.0, 0.0, 0.0, 0.0);
        return;
    }
    // Rays are fewer than pixels. A pixel's own, if it has one; else of the four nearest the one
    // from the surface most like this pixel's, and between equals another each frame, so that
    // neighbours do not share their noise. Where none of the four reflects, of the twelve around.
    // Where there is a ray to each, the nearest is its own.
    float vary = all(traced >= inner) ? 0.0 : 0.4;
    float2 at = uv * (float2)traced - 0.5;
    int2 first = (int2)floor(at);
    float best = -1e9;
    float4 ray = float4(0.0, 0.0, 0.0, 0.0);
    float roughness = roughness_of(normals_in[pixel]);
    bool to_each = halved() && all(traced == size);
    if (to_each) {
        ray = gathered(id.xy, pixel, position, n, z);
        best = ray.a >= 0.0 ? 0.0 : best;
    }
    for (int i = 0; !to_each && i < 20 && (i < 4 || best < -1e8); i++) {
        int2 step = i < 4 ? int2(i & 1, i >> 1) : int2((i - 4) & 3, (i - 4) >> 2) - 1;
        int2 texel = clamp(first + step, int2(0, 0), (int2)traced - 1);
        uint2 from = shot_from(texel);
        if (!reflects(from) || raw_in[texel].a < 0.0) {
            continue;
        }
        float4 surface = normals_in[from];
        float3 there = linear_depth(from) * toward(((float2)from + 0.5) / (float2)size);
        float off = abs(dot(n, there - position)) / max(abs(z), 1e-3);
        float2 away = abs((float2)from - (float2)pixel);
        float score = 8.0 * dot(n, oct24(surface.rgb)) - 4.0 * abs(roughness_of(surface) - roughness) - min(off * 200.0, 4.0)
            - 0.5 * (away.x + away.y) + vary * hash(id.xy * 4u + uint2(i & 1, i >> 1), seed);
        if (score > best) {
            best = score;
            ray = raw_in[texel];
        }
    }
    // No ray near it reflects: the title's own result stays (`apply` looks for the albedo).
    if (best < -1e8) {
        out2[id.xy] = float4(octahedral(n), roughness, 0.0);
        out3[id.xy] = float4(0.0, 0.0, 0.0, 0.0);
        out4[id.xy] = float4(0.0, 0.0, 0.0, 0.0);
        return;
    }
    out2[id.xy] = float4(octahedral(n), roughness, 0.0);
    float seen = dot(n, -normalize(position));
#if WATER
    float3 albedo = reflected(float3(0.02, 0.02, 0.02), roughness * roughness, seen);
#else
    float3 albedo;
    if ((flags & 16u) != 0u) {
        albedo = reflected(title_f0(pixel), roughness * roughness, seen);
    } else {
        // That of most surfaces.
        float gloss = 1.0 - roughness;
        albedo = 0.04 + 0.2 * gloss * gloss * gloss * gloss;
    }
#endif
    // Never 0, which says that nothing reflects here.
    out3[id.xy] = float4(sqrt(max(albedo, 0.0004)), 0.0);
    out4[id.xy] = float4(min(ray.rgb * exposure, 65000.0), ray.a);
}

float3 unpacked(uint bits) {
    return (float3)(uint3(bits, bits >> 9, bits >> 18) & 511u) * exp2((float)(bits >> 27) - 24.0);
}

// The title's own result, kept before `apply` writes over it.
[numthreads(8, 8, 1)]
void before(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= size)) {
        return;
    }
    bool as_packed = title[42].x != 0u;
    float3 c = float3(0.0, 0.0, 0.0);
    if ((flags & (as_packed ? 4u : 2u)) != 0u) {
        c = as_packed ? unpacked(out5[id.xy]) : out4[id.xy].rgb;
    }
    out0[id.xy] = float4(c, 1.0);
}

#if WATER
// How far apart on the water (metres) a pixel and the one above or below it are: the nearer of the
// two, for the other can be behind a wave.
float apart(int2 pixel) {
    float3 here = linear_depth(pixel) * toward(((float2)pixel + 0.5) / (float2)size);
    float least = 1e6;
    for (int y = -1; y <= 1; y += 2) {
        int2 q = pixel + int2(0, y);
        if (q.y < 0 || q.y >= (int)size.y || !reflects(q)) {
            continue;
        }
        float3 there = linear_depth(q) * toward(((float2)q + 0.5) / (float2)size);
        least = min(least, length(there - here));
    }
    return least > 1e5 ? 0.0 : least;
}
#endif

// The denoiser's light `c` held to what the title's own result (t7) shows. The denoiser filters over
// a surface as if it were smooth: where a road's or a wave's bumps turn the reflection by more than
// its roughness spreads it, that draws the picture in it out of shape, and with little roughness
// there is no noise to be rid of. The title's stays there. Elsewhere the denoiser's is taken as far
// as the title's goes around the pixel, so that nothing trails.
float3 held(uint2 pixel, float3 c) {
    float3 own = kind_in[pixel].rgb;
    if (!all(isfinite(own))) {
        return c;
    }
    float4 surface = normals_in[pixel];
    float3 n = oct24(surface.rgb);
    float3 low = own, high = own;
    float bumps = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 q = (int2)pixel + int2(x, y);
            if (any(q < 0) || any(q >= (int2)size) || !reflects(q)) {
                continue;
            }
            float same = dot(n, oct24(normals_in[q].rgb));
            // Farther turned it is another surface.
            if (same < 0.9) {
                continue;
            }
            float3 there = kind_in[q].rgb;
            low = min(low, there);
            high = max(high, there);
            bumps = max(bumps, 1.0 - same);
        }
    }
    float roughness = roughness_of(surface);
    float spread_by = max(roughness * roughness, 1e-3);
    // The angle between the two, against that of the lobe. Eight bits' worth of a turn is none.
    float turn = max(sqrt(2.0 * bumps) - 0.002, 0.0) / spread_by;
    float trust = saturate(1.5 - turn);
#if WATER
    // Far off, whole waves lie between a pixel and the next: neither the normals around it nor its
    // roughness tell of them, and the denoiser would draw the picture in them flat.
    trust *= 1.0 - smoothstep(0.1, 0.5, apart((int2)pixel));
#else
    trust *= smoothstep(0.06, 0.18, roughness);
#endif
    return lerp(own, clamp(c, low, high), trust);
}

uint rgb9e5(float3 c) {
    c = clamp(c, 0.0, asfloat(0x477f8000u));
    float top = max(max(asfloat(0x37800000u), c.r), max(c.g, c.b));
    uint e = (asuint(top) + 0x07804000u) & 0x7f800000u;
    uint3 m = asuint(c + asfloat(e));
    return ((e << 4) + 0x10000000u) | (m.b << 18) | (m.g << 9) | (m.r & 0x1ffu);
}

[numthreads(8, 8, 1)]
void apply(uint3 id : SV_DispatchThreadID) {
    bool counted = (flags & 1u) != 0u;
    if (counted && all(id.xy == 0u)) {
        counts.InterlockedAdd(4, 1u);
        counts.Store4(16, uint4(title[SIZE_AT].xy, title[TRACED_AT].xy));
    }
    bool as_packed = title[42].x != 0u;
    if (any(id.xy >= size) || !same_size() || (flags & (as_packed ? 4u : 2u)) == 0u || !reflects(id.xy)) {
        return;
    }
    float4 found = halved() ? spread(id.xy) : float4(raw_in[id.xy].rgb, motion_in[id.xy].x > 0.0 ? 1.0 : 0.0);
    float3 c = found.rgb / exposure;
    if (found.a == 0.0 || !all(isfinite(c))) {
        return;
    }
    c = max(c, 0.0);
    if ((flags & 128u) != 0u) {
        c = held(id.xy, c);
    }
    if (counted) {
        counts.InterlockedAdd(0, 1u);
    }
    if ((flags & 64u) != 0u) {
        return;
    }
    if (as_packed) {
        out5[id.xy] = rgb9e5(c);
    } else {
        out4[id.xy] = float4(c, 0.0);
    }
}
