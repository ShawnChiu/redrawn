// The middle of the window goes ahead, and what is further from it hangs back like jelly.
// "glide.hlsl" and "../open/zoom.hlsl" say what there is for such a file.

static const float SOFT = 0.12;  // how far it hangs back at most, as a part of the way

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float2 way = redrawn_to.xy - redrawn_from.xy;
    float2 across = normalize(float2(-way.y, way.x) + 1e-6);
    // From -1 to 1, from one end of the window to the other.
    float place = 2 * dot(uv - 0.5, across);
    float back = SOFT * place * place * sin(3.14159 * saturate(redrawn_progress));
    // What is seen here is what would be further ahead.
    return redrawn_window(uv + way * back / redrawn_size);
}
