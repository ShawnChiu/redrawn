// What move = "glide" does, as a place to begin.
//
// All that "../open/zoom.hlsl" says holds for a file that draws a window while it goes to another place, and:
//
//   uv         as seen from where the window glides to its new place. So nothing has to be done for that
//   From, To   where it was and where it will be: From.xy is the upper left corner, in pixels from that of the screen, and
//              From.zw is how wide and high it is
//   Progress   how much of the way is done, from 0 to 1
//
// This is the window at another place than where it glides, in this example where it was:
//
//   Window((at.xy - From.xy) / From.zw)

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    return Window(uv);
}
