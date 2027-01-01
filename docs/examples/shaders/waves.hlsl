// Lets the active window sway as if it lay under water. All others keep still.
//
// It only looks that way: clicks go to where things really are. The middle sways most and the sides not at all, so
// that nothing is missing there.

// How far it sways, and how long a wave is, at 100 %.
static const float Strength = 6;
static const float Length = 110;

// How many waves pass in a second.
static const float Speed = 0.4;

float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target
{
    static const float Turn = 6.2832;
    float2 wave = sin((at.yx / (Length * redrawn_scale) + redrawn_time * Speed) * Turn);
    float2 still = 4 * uv * (1 - uv);
    float2 sway = wave * still.x * still.y * Strength * redrawn_scale * redrawn_active;

    // `uv` goes from 0 to 1, so pixels have to be divided by the size of the window.
    float4 color = redrawn_picture.Sample(redrawn_smooth, uv + sway / redrawn_size);

    // A little light on the waves.
    color.rgb *= 1 + 0.08 * wave.x * still.x * still.y * redrawn_active;
    return color;
}
