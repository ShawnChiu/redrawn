// The new contents come in from the left behind a soft edge, so that there are never two texts on top of each other. What
// is there for such a file is explained in crop.hlsl.

// How wide the edge is.
static const float Soft = 160;

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    // Where there is only one of them, it is seen at once.
    if (any(at.xy >= NewSize))
        return Old[min(at.xy, OldSize - 1)];
    if (any(at.xy >= OldSize))
        return New[at.xy];

    float soft = Soft * Scale;
    float edge = Progress * (min(OldSize.x, NewSize.x) + soft);
    return lerp(Old[at.xy], New[at.xy], smoothstep(edge, edge - soft, at.x));
}
