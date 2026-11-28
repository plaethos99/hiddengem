use hiddengem_core::{Point, Rect};
use std::ffi::c_void;
use std::mem::size_of;
use windows::core::{s, Interface};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
    ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD,
    D3D11_BLEND_SRC_ALPHA, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_RENDER_TARGET_BLEND_DESC,
    D3D11_SAMPLER_DESC, D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISwapChain1, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetCursorInfo, GetIconInfo, CURSORINFO, DI_NORMAL, HCURSOR, ICONINFO,
};

const QUAD_HLSL: &str = r#"
cbuffer QuadParams : register(b0) {
    float4 rect; // left, top, right, bottom in NDC (-1..1)
};

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

VSOut vs_main(uint vid : SV_VertexID) {
    float2 uvs[6] = {
        float2(0.0, 0.0), float2(1.0, 0.0), float2(0.0, 1.0),
        float2(0.0, 1.0), float2(1.0, 0.0), float2(1.0, 1.0)
    };
    float2 uv = uvs[vid];
    float x = lerp(rect.x, rect.z, uv.x);
    float y = lerp(rect.y, rect.w, uv.y);
    VSOut o;
    o.pos = float4(x, y, 0.0, 1.0);
    o.uv = uv;
    return o;
}

Texture2D tex0 : register(t0);
SamplerState samp0 : register(s0);

float4 ps_main(VSOut i) : SV_TARGET {
    return tex0.Sample(samp0, i.uv);
}
"#;

#[repr(C)]
struct QuadParams {
    rect: [f32; 4],
}

pub struct D3D11Compositor {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    blend_state: ID3D11BlendState,
    cbuffer: ID3D11Buffer,
    width: u32,
    height: u32,
    last_hcursor: isize,
    cursor_hotspot: (i32, i32),
    cursor_srv: Option<ID3D11ShaderResourceView>,
}

impl D3D11Compositor {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self, String> {
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let feature_levels = [D3D_FEATURE_LEVEL_11_0];

        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;
        }

        let device = device.ok_or("D3D11 device is None")?;
        let context = context.ok_or("D3D11 context is None")?;

        let dxgi_device: IDXGIDevice = device
            .cast()
            .map_err(|e| format!("Cast IDXGIDevice failed: {e}"))?;
        let adapter = unsafe {
            dxgi_device
                .GetAdapter()
                .map_err(|e| format!("GetAdapter failed: {e}"))?
        };
        let factory: IDXGIFactory2 = unsafe {
            adapter
                .GetParent()
                .map_err(|e| format!("GetParent IDXGIFactory2 failed: {e}"))?
        };

        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width.max(1),
            Height: height.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: 0,
        };

        let swap_chain = unsafe {
            factory
                .CreateSwapChainForHwnd(&device, hwnd, &sc_desc, None, None)
                .map_err(|e| format!("CreateSwapChainForHwnd failed: {e}"))?
        };

        let (vs, ps) = compile_shaders(&device)?;
        let sampler = create_sampler(&device)?;
        let blend_state = create_blend_state(&device)?;
        let cbuffer = create_cbuffer(&device)?;

        let mut compositor = Self {
            device,
            context,
            swap_chain,
            rtv: None,
            vs,
            ps,
            sampler,
            blend_state,
            cbuffer,
            width: width.max(1),
            height: height.max(1),
            last_hcursor: 0,
            cursor_hotspot: (0, 0),
            cursor_srv: None,
        };
        compositor.create_rtv()?;
        Ok(compositor)
    }

    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }

    pub fn context(&self) -> &ID3D11DeviceContext {
        &self.context
    }

    fn create_rtv(&mut self) -> Result<(), String> {
        let back_buffer: ID3D11Texture2D = unsafe {
            self.swap_chain
                .GetBuffer(0)
                .map_err(|e| format!("SwapChain::GetBuffer failed: {e}"))?
        };
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        unsafe {
            self.device
                .CreateRenderTargetView(&back_buffer, None, Some(&mut rtv))
                .map_err(|e| format!("CreateRenderTargetView failed: {e}"))?;
        }
        self.rtv = rtv;
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.width = width;
        self.height = height;
        self.rtv = None;
        unsafe {
            self.context.OMSetRenderTargets(None, None);
            self.swap_chain
                .ResizeBuffers(
                    0,
                    width,
                    height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
                .map_err(|e| format!("ResizeBuffers failed: {e}"))?;
        }
        self.create_rtv()
    }

    pub fn begin_frame(&self, backdrop_rgb: [f32; 3]) {
        let Some(ref rtv) = self.rtv else {
            return;
        };
        let clear = [backdrop_rgb[0], backdrop_rgb[1], backdrop_rgb[2], 1.0];
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: self.width as f32,
            Height: self.height as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };

        unsafe {
            self.context.ClearRenderTargetView(rtv, &clear);
            self.context
                .OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            self.context.RSSetViewports(Some(&[viewport]));
            self.context
                .IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.ps, None);
            self.context
                .PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            self.context
                .OMSetBlendState(&self.blend_state, None, 0xFFFF_FFFF);
        }
    }

    pub fn draw_window_texture(
        &self,
        srv: &ID3D11ShaderResourceView,
        win_bounds: &Rect,
        mon_bounds: &Rect,
    ) {
        let mw = mon_bounds.width().max(1) as f32;
        let mh = mon_bounds.height().max(1) as f32;

        let nx0 = ((win_bounds.left - mon_bounds.left) as f32 / mw) * 2.0 - 1.0;
        let nx1 = ((win_bounds.right - mon_bounds.left) as f32 / mw) * 2.0 - 1.0;
        let ny0 = 1.0 - ((win_bounds.top - mon_bounds.top) as f32 / mh) * 2.0;
        let ny1 = 1.0 - ((win_bounds.bottom - mon_bounds.top) as f32 / mh) * 2.0;

        self.draw_ndc_quad(srv, [nx0, ny0, nx1, ny1]);
    }

    pub fn draw_cursor(&mut self, pos: Point, mon_bounds: &Rect) {
        self.refresh_cursor_texture();
        let Some(ref srv) = self.cursor_srv else {
            return;
        };

        let cursor_size = 32;
        let left = pos.x - self.cursor_hotspot.0;
        let top = pos.y - self.cursor_hotspot.1;
        let cursor_rect = Rect {
            left,
            top,
            right: left + cursor_size,
            bottom: top + cursor_size,
        };
        self.draw_window_texture(srv, &cursor_rect, mon_bounds);
    }

    fn draw_ndc_quad(&self, srv: &ID3D11ShaderResourceView, ndc_rect: [f32; 4]) {
        let params = QuadParams { rect: ndc_rect };
        unsafe {
            self.context.UpdateSubresource(
                &self.cbuffer,
                0,
                None,
                &params as *const QuadParams as *const c_void,
                0,
                0,
            );
            self.context
                .VSSetConstantBuffers(0, Some(&[Some(self.cbuffer.clone())]));
            self.context
                .PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            self.context.Draw(6, 0);
        }
    }

    pub fn end_frame(&self) {
        unsafe {
            let _ = self.swap_chain.Present(1, DXGI_PRESENT(0));
        }
    }

    pub fn present_existing(&self) {
        unsafe {
            let _ = self.swap_chain.Present(1, DXGI_PRESENT(0));
        }
    }

    fn refresh_cursor_texture(&mut self) {
        unsafe {
            let mut ci = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            if GetCursorInfo(&mut ci).is_err() || ci.hCursor.0.is_null() {
                return;
            }
            let hcur_id = ci.hCursor.0 as isize;
            if hcur_id == self.last_hcursor && self.cursor_srv.is_some() {
                return;
            }

            if let Some((srv, hotspot)) = capture_hcursor_to_srv(&self.device, ci.hCursor) {
                self.last_hcursor = hcur_id;
                self.cursor_hotspot = hotspot;
                self.cursor_srv = Some(srv);
            }
        }
    }
}

fn compile_shaders(
    device: &ID3D11Device,
) -> Result<(ID3D11VertexShader, ID3D11PixelShader), String> {
    unsafe {
        let mut vs_blob = None;
        let mut err_blob = None;
        D3DCompile(
            QUAD_HLSL.as_ptr() as *const c_void,
            QUAD_HLSL.len(),
            None,
            None,
            None,
            s!("vs_main"),
            s!("vs_5_0"),
            0,
            0,
            &mut vs_blob,
            Some(&mut err_blob),
        )
        .map_err(|e| format!("VS D3DCompile failed: {e}"))?;
        let vs_blob = vs_blob.ok_or("VS blob is None")?;

        let mut ps_blob = None;
        D3DCompile(
            QUAD_HLSL.as_ptr() as *const c_void,
            QUAD_HLSL.len(),
            None,
            None,
            None,
            s!("ps_main"),
            s!("ps_5_0"),
            0,
            0,
            &mut ps_blob,
            Some(&mut err_blob),
        )
        .map_err(|e| format!("PS D3DCompile failed: {e}"))?;
        let ps_blob = ps_blob.ok_or("PS blob is None")?;

        let mut vs = None;
        let vs_slice = std::slice::from_raw_parts(
            vs_blob.GetBufferPointer() as *const u8,
            vs_blob.GetBufferSize(),
        );
        device
            .CreateVertexShader(vs_slice, None, Some(&mut vs))
            .map_err(|e| format!("CreateVertexShader failed: {e}"))?;

        let mut ps = None;
        let ps_slice = std::slice::from_raw_parts(
            ps_blob.GetBufferPointer() as *const u8,
            ps_blob.GetBufferSize(),
        );
        device
            .CreatePixelShader(ps_slice, None, Some(&mut ps))
            .map_err(|e| format!("CreatePixelShader failed: {e}"))?;

        Ok((vs.unwrap(), ps.unwrap()))
    }
}

fn create_sampler(device: &ID3D11Device) -> Result<ID3D11SamplerState, String> {
    let desc = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        MaxLOD: f32::MAX,
        ..Default::default()
    };
    let mut sampler = None;
    unsafe {
        device
            .CreateSamplerState(&desc, Some(&mut sampler))
            .map_err(|e| format!("CreateSamplerState failed: {e}"))?;
    }
    Ok(sampler.unwrap())
}

fn create_blend_state(device: &ID3D11Device) -> Result<ID3D11BlendState, String> {
    let mut desc = D3D11_BLEND_DESC::default();
    desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
        BlendEnable: true.into(),
        SrcBlend: D3D11_BLEND_SRC_ALPHA,
        DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOp: D3D11_BLEND_OP_ADD,
        SrcBlendAlpha: D3D11_BLEND_ONE,
        DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
        BlendOpAlpha: D3D11_BLEND_OP_ADD,
        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
    };
    let mut state = None;
    unsafe {
        device
            .CreateBlendState(&desc, Some(&mut state))
            .map_err(|e| format!("CreateBlendState failed: {e}"))?;
    }
    Ok(state.unwrap())
}

fn create_cbuffer(device: &ID3D11Device) -> Result<ID3D11Buffer, String> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: size_of::<QuadParams>() as u32,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        ..Default::default()
    };
    let mut buf = None;
    unsafe {
        device
            .CreateBuffer(&desc, None, Some(&mut buf))
            .map_err(|e| format!("CreateBuffer failed: {e}"))?;
    }
    Ok(buf.unwrap())
}

unsafe fn capture_hcursor_to_srv(
    device: &ID3D11Device,
    hcursor: HCURSOR,
) -> Option<(ID3D11ShaderResourceView, (i32, i32))> {
    let mut icon_info = ICONINFO::default();
    let hotspot = if GetIconInfo(hcursor, &mut icon_info).is_ok() {
        if !icon_info.hbmColor.is_invalid() {
            let _ = DeleteObject(icon_info.hbmColor);
        }
        if !icon_info.hbmMask.is_invalid() {
            let _ = DeleteObject(icon_info.hbmMask);
        }
        (icon_info.xHotspot as i32, icon_info.yHotspot as i32)
    } else {
        (0, 0)
    };

    let size = 32i32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let hdc = CreateCompatibleDC(None);
    let mut bits_ptr: *mut c_void = std::ptr::null_mut();
    let hbm = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()?;
    let old = SelectObject(hdc, hbm);

    let pixel_count = (size * size) as usize;
    let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, pixel_count * 4);
    pixels.fill(0);

    let _ = DrawIconEx(hdc, 0, 0, hcursor, size, size, 0, None, DI_NORMAL);

    // Ensure monochrome cursors (which leave alpha=0 on non-black pixels) remain visible
    let has_alpha = pixels.chunks_exact(4).any(|px| px[3] > 0);
    if !has_alpha {
        for px in pixels.chunks_exact_mut(4) {
            if px[0] > 0 || px[1] > 0 || px[2] > 0 {
                px[3] = 255;
            }
        }
    }

    let tex_desc = D3D11_TEXTURE2D_DESC {
        Width: size as u32,
        Height: size as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    let init_data = D3D11_SUBRESOURCE_DATA {
        pSysMem: bits_ptr,
        SysMemPitch: (size * 4) as u32,
        SysMemSlicePitch: 0,
    };

    let mut tex = None;
    let ok = device
        .CreateTexture2D(&tex_desc, Some(&init_data), Some(&mut tex))
        .is_ok();

    SelectObject(hdc, old);
    let _ = DeleteObject(hbm);
    let _ = DeleteDC(hdc);

    if !ok {
        return None;
    }
    let tex = tex?;
    let mut srv = None;
    device
        .CreateShaderResourceView(&tex, None, Some(&mut srv))
        .ok()?;
    Some((srv?, hotspot))
}
