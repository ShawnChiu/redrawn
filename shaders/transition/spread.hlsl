// What a window will look like spreads from its middle, in a circle with a soft edge.
//
//   transition = { style = "spread.hlsl", time = 0.5 }
//
// Such a file draws what is in a window while its look changes, for example because it gets the focus. The border, the
// shadow and what shows through go on by themselves. It is the same kind of file as for `resize`, and one file can be for
// both. What is there for it is explained in shaders/resize/crop.hlsl, but some of it means something else here:
//
//   Old       the window as it was seen when the change began, with its shader and its colours. Nothing moves in it
//   New       the window as it is now, with the shader and the colours that it will have
//   Progress  how far it is, from 0 to 1, along the curve of `transition`
//
// At 0 it should return Old, and at 1 New, or something is seen to jump there. OldSize and NewSize are the same, unless the
// window gets another size on the way.

// How wide the edge is, as a part of the way to the corners.
static const float Soft = 0.4;

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    // 0 in the middle and 1 in the corners.
    float far = length(at.xy - Size / 2) / length(Size / 2);
    float edge = Progress * (1 + Soft);
    float4 before = Old[min(at.xy, OldSize - 1)];
    float4 after = New[min(at.xy, NewSize - 1)];
    return lerp(before, after, smoothstep(edge, edge - Soft, far));
}
