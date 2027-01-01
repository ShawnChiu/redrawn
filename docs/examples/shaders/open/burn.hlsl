// The window burns away when it closes, and comes out of the fire when it opens. It looks best with some time for it:
//     close = { style = "burn.hlsl", time = 0.8, curve = "linear" }
// "zoom.hlsl" says what there is for such a file.

static const float3 FIRE = float3(1, 0.45, 0.1);

float Random(float2 at)
{
    return frac(sin(dot(at, float2(12.9898, 78.233))) * 43758.5453);
}

// Clouds, each about 1 wide.
float Noise(float2 at)
{
    float2 i = floor(at), f = smoothstep(0, 1, frac(at));
    float top = lerp(Random(i), Random(i + float2(1, 0)), f.x);
    float bottom = lerp(Random(i + float2(0, 1)), Random(i + 1), f.x);
    return lerp(top, bottom, f.y);
}

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float2 place = uv * redrawn_size / redrawn_scale + 999 * redrawn_seed;
    float cloud = 0.6 * Noise(place / 90) + 0.3 * Noise(place / 30) + 0.1 * Noise(place / 8);
    // Below 0, the pixel has burnt already.
    float left = lerp(-0.15, 1.15, redrawn_progress) - cloud;

    float4 window = redrawn_window(uv) * smoothstep(0, 0.03, left);
    float glow = redrawn_window(uv).a * exp(-60 * left * left) * saturate(6 * redrawn_progress)
        * saturate(6 - 6 * redrawn_progress);
    window.rgb += FIRE * glow;
    return window;
}
