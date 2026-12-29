// The motion FSR 4's frame generation is given for what lies under a vehicle.
//
// A car's shadow and the light along its lower edge lie on the road and have the road's motion, but go with the car. In a chase camera the road
// streams under a car that stands still on the screen, so the generated picture draws them away from it, by half of the road's step. Where the
// earlier picture does not fit by the road's motion and does by that of the vehicle above the place, the place gets the vehicle's.
//
// The road that has just come out from under a vehicle was the vehicle in the earlier picture, by the road's motion: its colour is drawn on the road
// once more. Where a vehicle was is kept from frame to frame, and such a place gets the vehicle's motion, too: there it finds road in both.
//
// The finding about the shadow, and how a place is told, are Xiaohu's (crates/xiaohu-gpu/src/fsrfg/earlier.hlsl, GPL-3.0). Here a vehicle is known by the stencil.
//
// PASS 0: the picture's colours, in few bits. PASS 1: the motion, and where vehicles are.
cbuffer C : register(b0) {
    uint2 render;  // what was drawn, in pixels
    uint2 moving;  // the part of the motion that is used
    float2 scale;  // of a stored motion to pixels of what was drawn
    uint2 shown;   // the picture's size
    uint had;      // there is an earlier picture
    uint vehicle;  // the stencil's bits of one
};
Texture2D<float4> picture : register(t0);
Texture2D<float3> now : register(t1);
Texture2D<float3> before : register(t2);
Texture2D<float2> motion : register(t3);
Texture2D<uint2> stencil : register(t4);
Texture2D<float> was_vehicle : register(t5);
RWTexture2D<float3> light_out : register(u0);
RWTexture2D<float2> motion_out : register(u1);
RWTexture2D<float> vehicle_out : register(u2);

#if PASS == 0
[numthreads(8, 8, 1)]
void main(uint2 p : SV_DispatchThreadID) {
    if (any(p >= shown))
        return;
    float3 c = max(picture.Load(int3(p, 0)).rgb, 0);
    float most = max(c.r, max(c.g, c.b));
    light_out[p] = most > 1 ? c * (2 - 1 / most) / most : c; // more than white, in HDR
}
#else
float3 light(Texture2D<float3> from, float2 uv) {
    return from.Load(int3(min(uint2(saturate(uv) * float2(shown)), shown - 1), 0));
}

// How much the picture around `uv` differs from the earlier one, `moved` pixels away.
float differs(float2 uv, float2 moved) {
    float sum = 0;
    for (int y = -1; y <= 1; y++)
        for (int x = -1; x <= 1; x++) {
            float2 at = uv + float2(x, y) * 2 / float2(render);
            float3 d = abs(light(now, at) - light(before, at + moved / float2(render)));
            sum += max(d.r, max(d.g, d.b));
        }
    return sum / 9;
}

float2 stored(float2 uv) {
    return motion.Load(int3(min(uint2(uv * float2(moving)), moving - 1), 0));
}

bool drives(float2 uv) {
    // (The stencil is the second channel of its plane's view.)
    return (stencil.Load(int3(min(uint2(uv * float2(render)), render - 1), 0)).g & vehicle) != 0;
}

// A vehicle was at `uv` in the earlier frame, or right beside it: what is marked ends a little before what is seen.
bool drove(float2 uv) {
    int2 at = int2(uv * float2(moving));
    for (int y = -3; y <= 3; y += 3)
        for (int x = -3; x <= 3; x += 3)
            if (was_vehicle.Load(int3(clamp(at + int2(x, y), 0, int2(moving) - 1), 0)) > 0.5)
                return true;
    return false;
}

[numthreads(8, 8, 1)]
void main(uint2 p : SV_DispatchThreadID) {
    if (any(p >= moving))
        return;
    float2 uv = (float2(p) + 0.5) / float2(moving);
    float2 its = motion.Load(int3(p, 0));
    float2 moved = its * scale;
    bool vehicle_here = drives(uv);
    vehicle_out[p] = vehicle_here ? 1 : 0;
    if (had != 0 && dot(moved, moved) >= 4 && !vehicle_here) {
        float2 from = uv + moved / float2(render);
        bool uncovered = all(from >= 0) && all(from < 1) && drove(from);
        float road = uncovered ? 1 : differs(uv, moved);
        if (road >= 0.02) {
            // The vehicle is above its shadow, up to a fifth of the picture.
            [loop] for (int i = 1; i <= 40; i++) {
                float2 up = float2(uv.x, uv.y - i * 0.005);
                if (up.y < 0)
                    break;
                if (drives(up)) {
                    float2 other = stored(up);
                    if (distance(other * scale, moved) >= 2 && (uncovered || differs(uv, other * scale) < 0.4 * road))
                        its = other;
                    break;
                }
            }
        }
    }
    motion_out[p] = its;
}
#endif
