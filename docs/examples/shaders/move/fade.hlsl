// The window does not travel: it goes where it was, and comes where it will be.
// "glide.hlsl" and "../open/zoom.hlsl" say what there is for such a file.

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float4 before = redrawn_window((at.xy - redrawn_from.xy) / redrawn_from.zw) * saturate(1 - 2 * redrawn_progress);
    float4 after = redrawn_window((at.xy - redrawn_to.xy) / redrawn_to.zw) * saturate(2 * redrawn_progress - 1);
    return after + before * (1 - after.a);
}
