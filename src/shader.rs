//! An HLSL file of the user's, through which the picture of a window goes before it is shown.
use std::path::Path;
use windows::Win32::Graphics::Direct3D::Fxc::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::core::*;

/// In front of every file but one that declares a `cbuffer` itself. The slots and the first three fields are those
/// of the pixel shaders of Windows Terminal.
const DECLARATIONS: &str = "
Texture2D Picture : register(t0);
SamplerState Smooth : register(s0);
cbuffer Window : register(b0) { float Time; float Scale; float2 Size; float Active; float Dark; };
#line 1
";

/// Compiled from a file, for any device.
struct Compiled {
    code: ID3DBlob,
    /// Whether the picture changes by itself.
    uses_time: bool,
}

/// The error says where in the file, and what.
fn read(file: &Path) -> std::result::Result<Compiled, String> {
    let name = file.display().to_string();
    let source = std::fs::read(file).map_err(|e| format!("{name}: {e}"))?;
    let source = String::from_utf8_lossy(&source);
    let source = source.trim_start_matches('\u{feff}');
    let before = if source.contains("cbuffer") {
        ""
    } else {
        DECLARATIONS
    };
    let code = compile(&format!("{before}{source}"), &name, s!("ps_5_0"))?;
    let uses_time = uses_time(&code).map_err(|e| format!("{name}: {e}"))?;
    Ok(Compiled { code, uses_time })
}

fn compile(source: &str, name: &str, target: PCSTR) -> std::result::Result<ID3DBlob, String> {
    let name = format!("{name}\0");
    let (mut code, mut errors) = (None, None);
    let done = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR(name.as_ptr()),
            None,
            None,
            s!("main"),
            target,
            0,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    done.map_err(|e| match errors {
        Some(errors) => {
            let text = String::from_utf8_lossy(bytes(&errors));
            text.trim_end_matches(['\0', '\n']).to_string()
        }
        None => e.to_string(),
    })?;
    code.ok_or("no code".into())
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

/// `Time`, whatever the file calls it, is what the first buffer begins with.
fn uses_time(code: &ID3DBlob) -> Result<bool> {
    let code = bytes(code);
    let (mut shader, iid) = (None::<ID3D11ShaderReflection>, ID3D11ShaderReflection::IID);
    unsafe {
        D3DReflect(
            code.as_ptr().cast(),
            code.len(),
            &iid,
            (&raw mut shader).cast(),
        )?;
        let shader = shader.ok_or(Error::empty())?;
        let mut desc = D3D11_SHADER_DESC::default();
        shader.GetDesc(&mut desc)?;
        if desc.ConstantBuffers == 0 {
            return Ok(false);
        }
        let first = shader.GetConstantBufferByIndex(0).ok_or(Error::empty())?;
        let first = first.GetVariableByIndex(0).ok_or(Error::empty())?;
        let mut time = D3D11_SHADER_VARIABLE_DESC::default();
        first.GetDesc(&mut time)?;
        Ok(time.uFlags & D3D_SVF_USED.0 as u32 != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What becomes of a file with this in it.
    fn read(name: &str, source: &str) -> std::result::Result<Compiled, String> {
        let name = format!("desktop-stage-{}-{name}.hlsl", std::process::id());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, source).unwrap();
        let read = super::read(&file);
        std::fs::remove_file(&file).unwrap();
        read
    }

    fn body(text: &str) -> String {
        format!(
            "float4 main(float4 at : SV_Position, float2 uv : TEXCOORD) : SV_Target\n{{\n{text}\n}}\n"
        )
    }

    #[test]
    fn knows_which_shaders_change_by_themselves() {
        for (text, wanted) in [
            ("return Picture.Sample(Smooth, uv);", false),
            (
                "return Picture[at.xy] * Active * Dark * Scale / Size.x;",
                false,
            ),
            ("return Picture.Sample(Smooth, uv) * sin(Time);", true),
            ("float unused = Time; return Active;", false),
        ] {
            let read = read("time", &body(text)).map_err(|e| format!("{text}: {e}"));
            assert_eq!(read.unwrap().uses_time, wanted, "{text}");
        }
        assert!(read("mark", &format!("\u{feff}{}", body("return 1;"))).is_ok());
    }

    #[test]
    fn says_what_is_wrong_and_where() {
        for (name, text, wanted) in [
            ("name", body("return Pictures[at.xy];"), "name.hlsl(3,8"),
            (
                "main",
                "float4 other() : SV_Target { return 1; }".into(),
                "main",
            ),
            ("empty", String::new(), "main"),
        ] {
            let error = read(name, &text).err().unwrap();
            assert!(
                error.contains("error X") && error.contains(wanted),
                "{error}"
            );
        }
        let error = super::read(Path::new("no such file.hlsl")).err().unwrap();
        assert!(error.starts_with("no such file.hlsl: "), "{error}");
    }

    /// In the form of those of Windows Terminal, which bring their own declarations.
    #[test]
    fn takes_shaders_of_windows_terminal() {
        let declarations = "
            Texture2D shaderTexture;
            SamplerState samplerState;
            cbuffer PixelShaderSettings {
                float  Time;
                float  Scale;
                float2 Resolution;
                float4 Background;
            };
            float4 main(float4 pos : SV_POSITION, float2 tex : TEXCOORD) : SV_TARGET
            {
                float4 color = shaderTexture.Sample(samplerState, tex);";
        for (text, wanted) in [
            ("color.rgb *= 0.9 + 0.1 * sin(pos.y / Scale);", false),
            (
                "color.rgb *= 0.9 + 0.1 * sin(tex.y * Resolution.y + Time);",
                true,
            ),
        ] {
            let read = read(
                "terminal",
                &format!("{declarations}{text} return color; }}"),
            );
            assert_eq!(read.unwrap().uses_time, wanted, "{text}");
        }
    }
}
