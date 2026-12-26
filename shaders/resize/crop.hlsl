// What resize = "crop" does, as a place to begin: the old and the new contents both keep their size, only the sides of
// the window move over them, and where there are both, the old ones give way to the new ones.
//
// Such a file draws a window from the moment its size changes until it has got there. It is a function that is called for
// every pixel of the window and returns its colour. This is there for it:
//
//   at.xy     the place of the pixel, from the window's upper left corner, in pixels
//   uv        the same from 0 to 1
//   Old       the window as it was before. Old[at.xy] is the colour of exactly one pixel, and nothing beyond its size;
//             Old.Sample(Smooth, uv) is that at any place, stretched to the size that the window is seen with. If the
//             settings have a `shader` for the window, it is what has come out of that
//   New       the same with its new contents. For as long as the program has not painted them, the old ones
//   Progress  how far it is, from 0 to 1. It begins when the new contents are there, and follows the curve from the
//             settings
//   Size      how wide and high the window is seen right now, in pixels
//   OldSize   how large it was, and Old is
//   NewSize   how large it will be, and New is
//   Scale     1.25 at 125 %. Multiply lengths by it, so that they look the same on every screen
//   Active    1 for the window that has the focus, otherwise 0
//   Dark      1 for a window with a dark frame, otherwise 0
//   Seed      a number from 0 to 1 that is another one every time, for patterns that are not to be the same again
//
// A colour has red, green, blue and alpha from 0 to 1. Red, green and blue are multiplied by alpha already. The corners,
// the border and the shadow are drawn by the stage: there is no need to leave them out.
//
// Save the file while the stage is running, and the next window that changes its size is drawn with it.

// How much at the end of the old contents is not seen over the new ones when the window grows: there often is a border or a
// scroll bar, which would be in the middle of it.
static const float End = 20;

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    bool isOld = all(at.xy < OldSize);
    bool isNew = all(at.xy < NewSize);
    bool isEnd = any(NewSize > OldSize && at.xy > OldSize - End * Scale);
    if (isOld && isNew)
        return lerp(Old[at.xy], New[at.xy], isEnd ? 1 : Progress);
    if (isOld)
        return Old[at.xy];
    if (isNew)
        return New[at.xy];

    // Wider than one of them and higher than the other: their last pixels go on.
    return lerp(Old[min(at.xy, OldSize - 1)], New[min(at.xy, NewSize - 1)], Progress);
}
