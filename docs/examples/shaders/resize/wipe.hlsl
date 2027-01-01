// The new contents come in from the left behind a soft edge, so that there are never two texts on top of each other. What
// is there for such a file is explained in crop.hlsl.

// How wide the edge is.
static const float Soft = 160;

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    // Where there is only one of them, it is seen at once.
    if (any(at.xy >= redrawn_new_size))
        return redrawn_old[min(at.xy, redrawn_old_size - 1)];
    if (any(at.xy >= redrawn_old_size))
        return redrawn_new[at.xy];

    float soft = Soft * redrawn_scale;
    float edge = redrawn_progress * (min(redrawn_old_size.x, redrawn_new_size.x) + soft);
    return lerp(redrawn_old[at.xy], redrawn_new[at.xy], smoothstep(edge, edge - soft, at.x));
}
