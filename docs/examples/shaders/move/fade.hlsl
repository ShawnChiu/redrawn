// The window does not travel: it goes where it was, and comes where it will be.
// "glide.hlsl" and "../open/zoom.hlsl" say what there is for such a file.

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float4 before = Window((at.xy - From.xy) / From.zw) * saturate(1 - 2 * Progress);
    float4 after = Window((at.xy - To.xy) / To.zw) * saturate(2 * Progress - 1);
    return after + before * (1 - after.a);
}
