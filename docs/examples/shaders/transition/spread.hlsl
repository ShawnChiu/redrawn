// What a window will look like spreads from its middle, in a circle with a soft edge.
//
//   transition = { style = "spread.hlsl", time = 0.5 }
//
// Such a file draws what is in a window while its look changes, for example because it gets the focus. The border, the
// shadow and what shows through go on by themselves. It is the same kind of file as for `resize`, and one file can be for
// both. What is there for it is explained in "../resize/crop.hlsl", but some of it means something else here:
//
//   redrawn_old       the window as it was seen when the change began, with its shader and its colours. Nothing moves in it
//   redrawn_new       the window as it is now, with the shader and the colours that it will have
//   redrawn_progress  how far it is, from 0 to 1, along the curve of `transition`
//
// At 0 it should return redrawn_old, and at 1 redrawn_new, or something is seen to jump there. redrawn_old_size and
// redrawn_new_size are the same, unless the window gets another size on the way.
//
// All names that redrawn gives to a file begin with redrawn_, also those that later versions add, and _redrawn_ is for its
// own use. A name of yours that begins with neither never clashes with them.
//
// Numbers of your own that are outside of functions need `static const` in front, as in
// `static const float Speed = 0.4;`. Without it they do not get their values, and the file is not used.

// How wide the edge is, as a part of the way to the corners.
static const float Soft = 0.4;

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    // 0 in the middle and 1 in the corners.
    float far = length(at.xy - redrawn_size / 2) / length(redrawn_size / 2);
    float edge = redrawn_progress * (1 + Soft);
    float4 before = redrawn_old[min(at.xy, redrawn_old_size - 1)];
    float4 after = redrawn_new[min(at.xy, redrawn_new_size - 1)];
    return lerp(before, after, smoothstep(edge, edge - Soft, far));
}
