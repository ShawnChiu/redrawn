// Windows that do not have the focus become a little darker and lose half of their colour.
//
// focus = "….hlsl" draws the windows that are not active. It is the same kind of file as for `shader`, and
// shaders/colours.hlsl tells what it is given. But the active window does not go through it, so that nothing comes between
// what you type and what you see: only on the way there and back it does. Windows that have a `shader` do not go through this
// as well, for that is told the same.
//
//   Active   goes from 1 to 0 when the window loses the focus, and back to 1 when it gets it again, in the time and along the
//            curve that the settings name
//
// At 1, the file should return the window as it is. Otherwise the change is seen when it stops drawing the window.

// What is left of the light and of the colour.
static const float Light = 0.8;
static const float Colour = 0.5;

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float4 color = Picture[at.xy];
    float grey = dot(color.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 dimmed = lerp(grey, color.rgb, Colour) * Light;
    return float4(lerp(dimmed, color.rgb, Active), color.a);
}
