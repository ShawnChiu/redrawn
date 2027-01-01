// Windows become a little darker and lose half of their colour. It is for those that do not have the focus:
//
//   [[rule]]
//   match = { focused = false }
//   shader = "dim.hlsl"
//
// The window with the focus does not go through it then, so that nothing comes between what you type and what you see. In
// between, windows go slowly from one to the other as `transition` in the settings says. What a file is told is explained in
// colours.hlsl, but this is what makes a difference here:
//
//   redrawn_amount  how much of this is to be seen, from 0 to 1. On the way it goes from one to the other, and at 0 the
//                   file has to return the window as it is. A file that does not use it fades over the window instead,
//                   which would look the same here

// What is left of the light and of the colour.
static const float Light = 0.8;
static const float Colour = 0.5;

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    float4 color = redrawn_picture[at.xy];
    float grey = dot(color.rgb, float3(0.2126, 0.7152, 0.0722));
    float3 dimmed = lerp(grey, color.rgb, Colour) * Light;
    return float4(lerp(color.rgb, dimmed, redrawn_amount), color.a);
}
