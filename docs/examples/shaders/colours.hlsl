// Turns light windows dark: white becomes nearly black and black becomes light, but red stays red and blue stays
// blue. Windows that are dark already are left alone.
//
// A shader is a function that is called for every pixel of a window and returns its colour. This is there for it:
//
//   at.xy            the place of the pixel, from the window's upper left corner, in pixels
//   uv               the same from 0 to 1
//   redrawn_picture  the window as it is. redrawn_picture.Sample(redrawn_smooth, uv) is its colour at any place, also
//                    between two pixels, and redrawn_picture[at.xy] is that of exactly one pixel
//   redrawn_size     how wide and high the window is, in pixels
//   redrawn_scale    1.25 at 125 %. Multiply lengths by it, so that they look the same on every screen
//   redrawn_time     seconds since redrawn was started, from 0 again after each hour. What comes round a whole number of
//                    times in an hour does not jump then. A window is drawn again and again only if the file uses it
//   redrawn_active   1 for the window that has the focus, otherwise 0. On the way from one to the other it follows
//                    `transition` in the settings
//   redrawn_dark     1 for a window with a dark frame, otherwise 0
//   redrawn_amount   how much of what the file does is to be seen: 1, but for the time in which a window goes from no file
//                    to this one, or back. A file that uses it does this change itself, and at 0 it has to return the
//                    window as it is. Without it, what the file draws fades over the window, as it does over that of
//                    another file
//
// All names that redrawn gives to a file begin with redrawn_, also those that later versions add, and _redrawn_ is for its
// own use. A name of yours that begins with neither never clashes with them.
//
// Numbers of your own that are outside of functions need `static const` in front, as in
// `static const float Speed = 0.4;`. Without it they do not get their values, and the file is not used.
//
// A colour has red, green, blue and alpha from 0 to 1. Red, green and blue are multiplied by alpha already: half
// transparent white is 0.5, 0.5, 0.5, 0.5. `main` has to have both `at` and `uv`, in this order.
//
// Save the file while the stage is running, and the windows change at once.

// What white becomes. More of it is easier on the eyes than pure black.
static const float3 Darkest = float3(0.09, 0.09, 0.11);

// The strength of red, green and blue. Less blue is warmer.
static const float3 Tint = float3(1.0, 0.95, 0.85);

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float4 color = redrawn_picture.Sample(redrawn_smooth, uv);
    if (redrawn_dark)
        return color;

    // Turns the lightness round and leaves the hue as it is.
    float highest = max(color.r, max(color.g, color.b));
    float lowest = min(color.r, min(color.g, color.b));
    float3 turned = color.rgb + color.a - highest - lowest;

    return float4(lerp(Darkest * color.a, Tint * color.a, turned), color.a);
}
