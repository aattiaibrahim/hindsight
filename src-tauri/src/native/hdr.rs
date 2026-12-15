//! HDR screens. With Windows HDR on, an ordinary 8-bit capture comes out grey and washed
//! out (Windows squashes the picture on the way in), and Desktop Duplication refuses the
//! screen altogether. So on an HDR screen, Windows Graphics Capture takes the picture as
//! it really is (16-bit scRGB, where 1.0 is 80 nits), and this turns it into the normal
//! 8-bit picture the rest of the engine records, as the screen shows ordinary (SDR)
//! things: divided by the "SDR content brightness" Windows uses, and anything brighter
//! than that white held at white in its own colour (no washed-out look, no colour shift).
//! One small draw per frame on the graphics card.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow};
use windows::core::{PCSTR, Result, s};

use super::gpu::{self, Gpu};

/// Windows' own default "SDR content brightness" (200 nits), for when it can't be read.
const DEFAULT_WHITE: f32 = 2.5;

const HLSL: &str = r#"
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint id : SV_VertexID) {
    V o;
    o.uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}
Texture2D pic : register(t0);
cbuffer C : register(b0) { float white; float3 unused; };
float4 ps(V i) : SV_Target {
    // Linear light, SDR white at 1.0.
    float3 c = max(pic.Load(int3(i.pos.xy, 0)).rgb, 0) / white;
    // Brighter than white: as bright as white, in the same colour.
    float m = max(max(c.r, c.g), c.b);
    if (m > 1) c /= m;
    // The sRGB curve, as an ordinary screen shows it.
    float3 lo = 12.92 * c;
    float3 hi = 1.055 * pow(abs(c), 1.0 / 2.4) - 0.055;
    return float4(c <= 0.0031308 ? lo : hi, 1);
}
"#;

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    unsafe {
        let mut code: Option<ID3DBlob> = None;
        let mut errors: Option<ID3DBlob> = None;
        D3DCompile(HLSL.as_ptr() as *const _, HLSL.len(), PCSTR::null(), None, None, entry, target, 0, 0, &mut code, Some(&mut errors))?;
        let code = code.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        Ok(std::slice::from_raw_parts(code.GetBufferPointer() as *const u8, code.GetBufferSize()).to_vec())
    }
}

/// The SDR white of a screen with HDR on (in scRGB, 1.0 = 80 nits); None: HDR is off.
pub fn white_of_monitor(hmon: HMONITOR) -> Option<f32> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo) }.as_bool() {
        return None;
    }
    let name = String::from_utf16_lossy(&info.szDevice).trim_end_matches('\0').to_string();
    white_of(&name)
}

/// The same, for the screen a window is on.
pub fn white_of_window(hwnd: HWND) -> Option<f32> {
    white_of_monitor(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
}

/// The SDR white of the screen \\.\DISPLAYn with HDR on; None: HDR is off.
pub fn white_of(display: &str) -> Option<f32> {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
    use windows::Win32::Graphics::Dxgi::IDXGIOutput6;
    use windows::core::Interface;
    let output = gpu::output_named(display)?;
    let desc = unsafe { output.cast::<IDXGIOutput6>().ok()?.GetDesc1().ok()? };
    if desc.ColorSpace != DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 {
        return None;
    }
    let white = sdr_white(display).unwrap_or_else(|| {
        crate::log!("[rewind] HDR on {display}: its SDR brightness couldn't be read, using Windows' default");
        DEFAULT_WHITE
    });
    Some(white)
}

/// Windows' "SDR content brightness" for a screen, in scRGB (1000 in Windows' units is
/// 80 nits, 1.0 here).
fn sdr_white(display: &str) -> Option<f32> {
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SDR_WHITE_LEVEL, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
        QueryDisplayConfig,
    };
    unsafe {
        let (mut np, mut nm) = (0u32, 0u32);
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).ok().ok()?;
        for p in &paths[..np as usize] {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
                continue;
            }
            let gdi = String::from_utf16_lossy(&src.viewGdiDeviceName).trim_end_matches('\0').to_string();
            if !gdi.eq_ignore_ascii_case(display) {
                continue;
            }
            let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
            w.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
            w.header.size = size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32;
            w.header.adapterId = p.targetInfo.adapterId;
            w.header.id = p.targetInfo.id;
            if DisplayConfigGetDeviceInfo(&mut w.header) != 0 || w.SDRWhiteLevel == 0 {
                return None;
            }
            return Some(white_from_level(w.SDRWhiteLevel));
        }
        None
    }
}

/// Windows' SDR white level (1000 = 80 nits) in scRGB, kept to what the slider allows.
fn white_from_level(level: u32) -> f32 {
    (level as f32 / 1000.0).clamp(1.0, 6.25)
}

/// Turns an HDR frame into the 8-bit picture.
pub struct ToneMap {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    constants: ID3D11Buffer,
    pub white: f32,
}

impl ToneMap {
    pub fn new(g: &Gpu, white: f32) -> Result<ToneMap> {
        unsafe {
            let (vsb, psb) = (compile(s!("vs"), s!("vs_4_0"))?, compile(s!("ps"), s!("ps_4_0"))?);
            let (mut vs, mut ps, mut constants) = (None, None, None);
            g.device.CreateVertexShader(&vsb, None, Some(&mut vs))?;
            g.device.CreatePixelShader(&psb, None, Some(&mut ps))?;
            let data = [white, 0.0, 0.0, 0.0];
            let desc = D3D11_BUFFER_DESC { ByteWidth: 16, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            let init = D3D11_SUBRESOURCE_DATA { pSysMem: data.as_ptr() as *const _, ..Default::default() };
            g.device.CreateBuffer(&desc, Some(&init), Some(&mut constants))?;
            Ok(ToneMap { vs: vs.unwrap(), ps: ps.unwrap(), constants: constants.unwrap(), white })
        }
    }

    /// Draw the HDR frame `src` into `target` (8-bit, the same size). Hold `Gpu::turn`.
    pub fn draw(&self, g: &Gpu, src: &ID3D11Texture2D, target: &ID3D11RenderTargetView, w: u32, h: u32) -> Result<()> {
        let c = &g.context;
        unsafe {
            let mut view = None;
            g.device.CreateShaderResourceView(src, None, Some(&mut view))?;
            c.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
            c.RSSetState(None);
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(&self.ps, None);
            c.PSSetShaderResources(0, Some(&[view]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            c.OMSetBlendState(None, None, 0xffff_ffff);
            c.Draw(3, 0);
            // Let go of them, so the frame can go on to the scaler.
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT};

    #[test]
    fn sdr_white_follows_windows_slider() {
        assert_eq!(white_from_level(1000), 1.0);
        assert_eq!(white_from_level(2500), 2.5);
        assert_eq!(white_from_level(0), 1.0);
        assert_eq!(white_from_level(99_000), 6.25);
    }

    fn half(x: f32) -> u16 {
        // f32 → f16 for the plain values used here (normal numbers, no rounding issues).
        if x == 0.0 {
            return 0;
        }
        let b = x.to_bits();
        let sign = ((b >> 16) & 0x8000) as u16;
        let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
        let man = ((b >> 13) & 0x3ff) as u16;
        sign | ((exp as u16) << 10) | man
    }

    /// SDR white comes out white, half of it as the sRGB curve says, a too-bright red
    /// stays red (not pink or white), and negatives are black. Drawn by Windows' software
    /// GPU, so it runs on any PC.
    #[test]
    fn hdr_frames_turn_into_the_normal_picture() {
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0};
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
        let white = 2.5;
        // Four pixels: SDR white, half of SDR white, red at 4x white, a negative value.
        let px: [[f32; 4]; 4] = [[white, white, white, 1.0], [white * 0.5, white * 0.5, white * 0.5, 1.0], [white * 4.0, white * 0.4, 0.0, 1.0], [-1.0, -1.0, -1.0, 1.0]];
        let data: Vec<u16> = px.iter().flat_map(|p| p.iter().map(|v| half(*v))).collect();
        unsafe {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: 4,
                Height: 1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let init = D3D11_SUBRESOURCE_DATA { pSysMem: data.as_ptr() as *const _, SysMemPitch: 4 * 8, ..Default::default() };
            let mut src = None;
            g.device.CreateTexture2D(&desc, Some(&init), Some(&mut src)).unwrap();
            let out = g.texture(4, 1, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET).unwrap();
            let mut rtv = None;
            g.device.CreateRenderTargetView(&out, None, Some(&mut rtv)).unwrap();
            let tm = ToneMap::new(&g, white).unwrap();
            {
                let _turn = g.turn();
                tm.draw(&g, src.as_ref().unwrap(), rtv.as_ref().unwrap(), 4, 1).unwrap();
            }
            let (_, _, bgra) = g.read_bgra(&out).unwrap();
            let p = |i: usize| (bgra[i * 4 + 2], bgra[i * 4 + 1], bgra[i * 4]);
            assert_eq!(p(0), (255, 255, 255), "SDR white");
            let (r, gg, b) = p(1);
            assert!((r as i32 - 188).abs() <= 2 && r == gg && gg == b, "half of white: {r} {gg} {b}");
            let (r, gg, b) = p(2);
            assert!(r == 255 && (gg as i32 - 89).abs() <= 3 && b == 0, "bright red stays red: {r} {gg} {b}");
            assert_eq!(p(3), (0, 0, 0), "negatives are black");
        }
    }
}
