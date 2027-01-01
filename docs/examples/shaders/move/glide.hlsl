// What move = "glide" does, as a place to begin.
//
// All that "../open/zoom.hlsl" says holds for a file that draws a window while it goes to another place, and:
//
//   uv                        as seen from where the window glides to its new place. So nothing has to be done for that
//   redrawn_from, redrawn_to  where it was and where it will be: redrawn_from.xy is the upper left corner, in pixels from
//                             that of the screen, and redrawn_from.zw is how wide and high it is
//   redrawn_progress          how much of the way is done, from 0 to 1
//
// This is the window at another place than where it glides, in this example where it was:
//
//   redrawn_window((at.xy - redrawn_from.xy) / redrawn_from.zw)
//
// All names that redrawn gives to a file begin with redrawn_, also those that later versions add, and _redrawn_ is for its
// own use. A name of yours that begins with neither never clashes with them.
//
// Numbers of your own that are outside of functions need `static const` in front, as in
// `static const float Speed = 0.4;`. Without it they do not get their values, and the file is not used.

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    return redrawn_window(uv);
}
