// Takes the background out of a window, so that the blurred desktop shows through between text and pictures.
//
// Change the two colours to those of your program. `redrawn_dark` is 1 for a window with a dark frame, and 0 for any other.

static const float3 LightBackground = float3(255, 255, 255) / 255;
static const float3 DarkBackground = float3(12, 12, 12) / 255;

// How much of it is left. 0 takes it out completely; with more of it, text is easier to read.
static const float Left = 0.3;

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float4 color = redrawn_picture.Sample(redrawn_smooth, uv);
    float3 background = redrawn_dark ? DarkBackground : LightBackground;

    // How far the colour is from the background, of all that it could be: 0 is the background itself.
    float3 away = color.rgb - background;
    float3 most = away > 0 ? 1 - background : background;
    float3 far = abs(away) / max(most, 0.001);
    float solid = saturate(max(far.r, max(far.g, far.b)));

    // The rest of it is background, and only that is taken out. So the smooth edges of letters get no fringe.
    float gone = (1 - solid) * (1 - Left);
    return float4(color.rgb - background * gone, 1 - gone) * color.a;
}
