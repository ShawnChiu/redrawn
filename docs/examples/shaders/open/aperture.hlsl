// The window grows a little out of its middle, and its corners, which are much rounder at first, open up to what they are.
// "zoom.hlsl" says what there is for such a file.

static const float SMALL = 0.944;  // how large it is at first
static const float ROUND = 0.146;  // how large its corners are then at most, as a part of its shorter half
static const float POWER = 2.618;  // what they are cut along: 2 is a circle, and more is squarer

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float open = saturate(redrawn_progress);
    uv = (uv - 0.5) / lerp(SMALL, 1, open) + 0.5;

    float2 middle = redrawn_size / 2;
    float radius = min(min(middle.x, middle.y) * ROUND, redrawn_radius * POWER);
    radius = lerp(max(radius, redrawn_radius), redrawn_radius, open);
    // How far outside of these corners the pixel is.
    float2 corner = max(abs(uv - 0.5) * redrawn_size - (middle - radius), 0) / max(radius, 1);
    float outside = (pow(pow(corner.x, POWER) + pow(corner.y, POWER), 1 / POWER) - 1) * radius;
    // Of what is beside the window, its shadow, there is less until they are as they will be.
    float isInside = all(uv > 0) && all(uv < 1) ? saturate(0.5 - outside) : open * open;
    // At the end, redrawn_window has cut them already.
    return redrawn_window(uv) * lerp(isInside, 1, step(1, open)) * open;
}
