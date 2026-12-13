//! Draws a picture over a frame on the GPU: the camera box and the mouse pointer.

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::*;
use windows::core::{PCSTR, s};

use super::gpu::Gpu;

pub enum Blend {
    /// By the picture's transparency.
    Alpha,
    /// The frame's colours turn into their opposites where the picture is white.
    Invert,
}

/// Draws a texture into a rectangle, blended by its transparency.
pub struct Blender {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    invert: ID3D11BlendState,
}

const BLEND_HLSL: &str = r#"
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint id : SV_VertexID) {
    V o;
    o.uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}
Texture2D pic : register(t0);
SamplerState smp : register(s0);
float4 ps(V i) : SV_Target { return pic.Sample(smp, i.uv); }
"#;

fn compile(entry: PCSTR, target: PCSTR) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let mut code: Option<ID3DBlob> = None;
        let mut errors: Option<ID3DBlob> = None;
        D3DCompile(BLEND_HLSL.as_ptr() as *const _, BLEND_HLSL.len(), PCSTR::null(), None, None, entry, target, 0, 0, &mut code, Some(&mut errors))?;
        let code = code.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        Ok(std::slice::from_raw_parts(code.GetBufferPointer() as *const u8, code.GetBufferSize()).to_vec())
    }
}

impl Blender {
    pub fn new(g: &Gpu) -> windows::core::Result<Blender> {
        unsafe {
            let (vsb, psb) = (compile(s!("vs"), s!("vs_4_0"))?, compile(s!("ps"), s!("ps_4_0"))?);
            let (mut vs, mut ps, mut sampler, mut blend) = (None, None, None, None);
            g.device.CreateVertexShader(&vsb, None, Some(&mut vs))?;
            g.device.CreatePixelShader(&psb, None, Some(&mut ps))?;
            let sd = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            g.device.CreateSamplerState(&sd, Some(&mut sampler))?;
            let mut bd = D3D11_BLEND_DESC::default();
            bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_SRC_ALPHA,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            g.device.CreateBlendState(&bd, Some(&mut blend))?;
            // White turns the colour under it into its opposite; black leaves it.
            bd.RenderTarget[0].SrcBlend = D3D11_BLEND_INV_DEST_COLOR;
            bd.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_COLOR;
            bd.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ZERO;
            bd.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_ONE;
            let mut invert = None;
            g.device.CreateBlendState(&bd, Some(&mut invert))?;
            Ok(Blender { vs: vs.unwrap(), ps: ps.unwrap(), sampler: sampler.unwrap(), blend: blend.unwrap(), invert: invert.unwrap() })
        }
    }

    /// Draw `view` at (x, y, width, height) of `target`. Hold `Gpu::turn` around it.
    pub fn draw(&self, g: &Gpu, target: &ID3D11RenderTargetView, view: &ID3D11ShaderResourceView, (x, y, w, h): (f32, f32, f32, f32), how: Blend) {
        let c = &g.context;
        unsafe {
            c.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: x, TopLeftY: y, Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 }]));
            c.RSSetState(None);
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(&self.ps, None);
            c.PSSetShaderResources(0, Some(&[Some(view.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            let blend = match how {
                Blend::Alpha => &self.blend,
                Blend::Invert => &self.invert,
            };
            c.OMSetBlendState(blend, Some(&[0.0; 4]), 0xffff_ffff);
            c.Draw(3, 0);
            // Let go of them, so the frame can go on to the scaler and the picture be updated.
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[None]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    /// Pointers land on the right pixels, also half off the screen. Drawn by Windows'
    /// software GPU, so it runs on any PC.
    #[test]
    fn pictures_land_where_they_should() {
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .unwrap();
        }
        let g = Gpu { device: device.unwrap(), context: context.unwrap(), adapter_name: "WARP".into() };
        let frame = g.texture(8, 8, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).unwrap();
        let pic = g.texture(2, 2, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE).unwrap();
        let (mut target, mut view) = (None, None);
        // Blue, see-through / see-through, green.
        let colours: [u8; 16] = [255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 255];
        unsafe {
            g.device.CreateRenderTargetView(&frame, None, Some(&mut target)).unwrap();
            g.device.CreateShaderResourceView(&pic, None, Some(&mut view)).unwrap();
            g.context.ClearRenderTargetView(target.as_ref().unwrap(), &[0.2, 0.2, 0.2, 1.0]);
            g.context.UpdateSubresource(&pic, 0, None, colours.as_ptr().cast(), 8, 0);
        }
        let (target, view) = (target.unwrap(), view.unwrap());
        let b = Blender::new(&g).unwrap();
        let px = |x: usize, y: usize| {
            let (w, _, d) = g.read_bgra(&frame).unwrap();
            let i = (y * w as usize + x) * 4;
            [d[i], d[i + 1], d[i + 2]]
        };
        let _turn = g.turn();
        b.draw(&g, &target, &view, (3.0, 4.0, 2.0, 2.0), Blend::Alpha);
        assert_eq!((px(3, 4), px(4, 4), px(3, 5), px(4, 5)), ([255, 0, 0], [51; 3], [51; 3], [0, 255, 0]));
        assert_eq!(px(5, 5), [51; 3]);
        // One pixel off the top left: only the green one shows.
        b.draw(&g, &target, &view, (-1.0, -1.0, 2.0, 2.0), Blend::Alpha);
        assert_eq!((px(0, 0), px(1, 0), px(1, 1)), ([0, 255, 0], [51; 3], [51; 3]));
        let white_corner: [u8; 16] = [255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        unsafe { g.context.UpdateSubresource(&pic, 0, None, white_corner.as_ptr().cast(), 8, 0) };
        b.draw(&g, &target, &view, (6.0, 6.0, 2.0, 2.0), Blend::Invert);
        assert_eq!((px(6, 6), px(7, 6), px(7, 7)), ([204; 3], [51; 3], [51; 3]));
    }
}
