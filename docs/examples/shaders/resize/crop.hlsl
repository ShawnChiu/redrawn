// What resize = "crop" does, as a place to begin: the old and the new contents both keep their size, only the sides of
// the window move over them, and where there are both, the old ones give way to the new ones.
//
// Such a file draws a window from the moment its size changes until it has got there. It is a function that is called for
// every pixel of the window and returns its colour. This is there for it:
//
//   at.xy             the place of the pixel, from the window's upper left corner, in pixels
//   uv                the same from 0 to 1
//   redrawn_old       the window as it was before. redrawn_old[at.xy] is the colour of exactly one pixel, and nothing
//                     beyond its size; redrawn_old.Sample(redrawn_smooth, uv) is that at any place, stretched to the size
//                     that the window is seen with. If the settings have a `shader` for the window, it is what has come
//                     out of that
//   redrawn_new       the same with its new contents. For as long as the program has not painted them, the old ones
//   redrawn_progress  how far it is, from 0 to 1. It begins when the new contents are there, and follows the curve from
//                     the settings
//   redrawn_size      how wide and high the window is seen right now, in pixels
//   redrawn_old_size  how large it was, and redrawn_old is
//   redrawn_new_size  how large it will be, and redrawn_new is
//   redrawn_scale     1.25 at 125 %. Multiply lengths by it, so that they look the same on every screen
//   redrawn_active    1 for the window that has the focus, otherwise 0
//   redrawn_dark      1 for a window with a dark frame, otherwise 0
//   redrawn_seed      a number from 0 to 1 that is another one every time, for patterns that are not to be the same again
//
// All names that redrawn gives to a file begin with redrawn_, also those that later versions add, and _redrawn_ is for its
// own use. A name of yours that begins with neither never clashes with them.
//
// Numbers of your own that are outside of functions need `static const` in front, as in
// `static const float Speed = 0.4;`. Without it they do not get their values, and the file is not used.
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
    bool isOld = all(at.xy < redrawn_old_size);
    bool isNew = all(at.xy < redrawn_new_size);
    bool isEnd = any(redrawn_new_size > redrawn_old_size && at.xy > redrawn_old_size - End * redrawn_scale);
    if (isOld && isNew)
        return lerp(redrawn_old[at.xy], redrawn_new[at.xy], isEnd ? 1 : redrawn_progress);
    if (isOld)
        return redrawn_old[at.xy];
    if (isNew)
        return redrawn_new[at.xy];

    // Wider than one of them and higher than the other: their last pixels go on.
    float4 before = redrawn_old[min(at.xy, redrawn_old_size - 1)];
    float4 after = redrawn_new[min(at.xy, redrawn_new_size - 1)];
    return lerp(before, after, redrawn_progress);
}
