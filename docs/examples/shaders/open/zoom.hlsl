// What open = "zoom" and close = "zoom" do, as a place to begin: the window becomes a little larger and is seen more and more.
//
// Such a file draws a window while it opens or closes, or, as move = "….hlsl", while it goes to another place. It is a function
// that is called for every pixel of the screen, not only of the window, and returns what is seen of the window there: nothing
// is drawn of it but that. This is there for it:
//
//   at.xy                 the place of the pixel, from the upper left corner of the screen, in pixels
//   uv                    the same as seen from the window: 0 to 1 is inside, and less or more is beside it
//   redrawn_window(uv)    the colour of the window there, with all that the stage puts around it: the corners, the border
//                         and the shadow, which reaches beyond 0 to 1. Any other place than uv can be asked for
//   redrawn_contents(uv)  the same without all that: only what the program has painted, up to square corners. If the
//                         settings have a `shader` for the window, both are what has come out of that
//   redrawn_progress      how far the window is open, from 0 to 1 when it opens and from 1 to 0 when it closes. It follows
//                         the curve from the settings, and some curves go beyond 1
//   redrawn_closing       1 when it closes, otherwise 0
//   redrawn_elapsed       how many seconds ago that began
//   redrawn_size          how wide and high the window is, in pixels
//   redrawn_screen        how wide and high the screen is
//   redrawn_radius        how far from each corner of the window its curve begins, in pixels
//   redrawn_scale         1.25 at 125 %. Multiply lengths by it, so that they look the same on every screen
//   redrawn_active        1 for the window that has the focus, otherwise 0
//   redrawn_dark          1 for a window with a dark frame, otherwise 0
//   redrawn_seed          a number from 0 to 1 that is another one every time, for patterns that are not to be the same
//                         again
//
// All names that redrawn gives to a file begin with redrawn_, also those that later versions add, and _redrawn_ is for its
// own use. A name of yours that begins with neither never clashes with them.
//
// Numbers of your own that are outside of functions need `static const` in front, as in
// `static const float Speed = 0.4;`. Without it they do not get their values, and the file is not used.
//
// A colour has red, green, blue and alpha from 0 to 1. Red, green and blue are multiplied by alpha already, so half of a
// window is redrawn_window(uv) * 0.5, and light that is added to what is behind has an alpha of 0. What is blurred behind
// the window is seen wherever the window is.
//
// Numbers beside the file in the settings, such as { style = "zoom.hlsl", y = 60 }, move the window as they do without one.
// Then uv already is where that has brought it.
//
// Save the file while the stage is running, and the next window that opens is drawn with it.

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float size = lerp(0.944, 1, redrawn_progress);
    return redrawn_window((uv - 0.5) / size + 0.5) * saturate(redrawn_progress);
}
