use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use windows::core::Interface;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
    D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

struct WindowCaptureSession {
    _item: GraphicsCaptureItem,
    frame_pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    last_size: SizeInt32,
    cached_texture: Option<ID3D11Texture2D>,
    cached_srv: Option<ID3D11ShaderResourceView>,
}

impl Drop for WindowCaptureSession {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.frame_pool.Close();
    }
}

/// Manages a pool of `Windows.Graphics.Capture` sessions—one per currently allowed HWND.
/// Captures each window's DWM backing texture cleanly even when hidden apps overlap it.
pub struct WgcSessionPool {
    d3d_device: ID3D11Device,
    d3d_context: ID3D11DeviceContext,
    winrt_device: IDirect3DDevice,
    sessions: HashMap<u64, WindowCaptureSession>,
}

impl WgcSessionPool {
    pub fn new(
        d3d_device: &ID3D11Device,
        d3d_context: &ID3D11DeviceContext,
    ) -> Result<Self, String> {
        let dxgi_device: IDXGIDevice = d3d_device
            .cast()
            .map_err(|e| format!("Failed to cast IDXGIDevice: {e}"))?;
        let inspectable = unsafe {
            CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)
                .map_err(|e| format!("CreateDirect3D11DeviceFromDXGIDevice failed: {e}"))?
        };
        let winrt_device: IDirect3DDevice = inspectable
            .cast()
            .map_err(|e| format!("Failed to cast IDirect3DDevice: {e}"))?;

        Ok(Self {
            d3d_device: d3d_device.clone(),
            d3d_context: d3d_context.clone(),
            winrt_device,
            sessions: HashMap::new(),
        })
    }

    /// Ensure capture sessions exist for all `active_hwnds` and close any stale sessions.
    pub fn sync_sessions(&mut self, active_hwnds: &[u64]) {
        let active_set: HashSet<u64> = active_hwnds.iter().copied().collect();
        self.sessions.retain(|id, _| active_set.contains(id));

        for &id in active_hwnds {
            if !self.sessions.contains_key(&id) {
                if let Ok(session) = self.create_session(id) {
                    self.sessions.insert(id, session);
                }
            }
        }
    }

    fn create_session(&self, window_id: u64) -> Result<WindowCaptureSession, String> {
        let hwnd = HWND(window_id as isize as *mut c_void);
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .map_err(|e| format!("IGraphicsCaptureItemInterop factory failed: {e}"))?;

        let item: GraphicsCaptureItem = unsafe {
            interop
                .CreateForWindow(hwnd)
                .map_err(|e| format!("CreateForWindow({window_id}) failed: {e}"))?
        };

        let size = item
            .Size()
            .map_err(|e| format!("GraphicsCaptureItem::Size failed: {e}"))?;
        if size.Width <= 0 || size.Height <= 0 {
            return Err("Window has zero capture size".into());
        }

        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &self.winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )
        .map_err(|e| format!("CreateFreeThreaded failed: {e}"))?;

        let session = frame_pool
            .CreateCaptureSession(&item)
            .map_err(|e| format!("CreateCaptureSession failed: {e}"))?;

        // Never capture OS cursor inside WGC frames; our compositor renders the smart cursor.
        let _ = session.SetIsCursorCaptureEnabled(false);
        // Disable yellow capture border on Windows 11+.
        let _ = session.SetIsBorderRequired(false);

        session
            .StartCapture()
            .map_err(|e| format!("StartCapture failed: {e}"))?;

        Ok(WindowCaptureSession {
            _item: item,
            frame_pool,
            session,
            last_size: size,
            cached_texture: None,
            cached_srv: None,
        })
    }

    /// Poll all active WGC frame pools for new frames and update cached GPU textures.
    pub fn poll_frames(&mut self) {
        let d3d_device = self.d3d_device.clone();
        let d3d_context = self.d3d_context.clone();
        let winrt_device = self.winrt_device.clone();

        for session in self.sessions.values_mut() {
            // Drain to the latest frame
            let mut latest_frame = None;
            while let Ok(frame) = session.frame_pool.TryGetNextFrame() {
                latest_frame = Some(frame);
            }

            let Some(frame) = latest_frame else {
                continue;
            };

            if let Ok(content_size) = frame.ContentSize() {
                if content_size.Width > 0
                    && content_size.Height > 0
                    && (content_size.Width != session.last_size.Width
                        || content_size.Height != session.last_size.Height)
                {
                    let _ = session.frame_pool.Recreate(
                        &winrt_device,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        2,
                        content_size,
                    );
                    session.last_size = content_size;
                    session.cached_texture = None;
                    session.cached_srv = None;
                }
            }

            if let Ok(surface) = frame.Surface() {
                if let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>() {
                    if let Ok(src_tex) = unsafe { access.GetInterface::<ID3D11Texture2D>() } {
                        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
                        unsafe { src_tex.GetDesc(&mut src_desc) };

                        let needs_alloc = match &session.cached_texture {
                            None => true,
                            Some(cached) => {
                                let mut cdesc = D3D11_TEXTURE2D_DESC::default();
                                unsafe { cached.GetDesc(&mut cdesc) };
                                cdesc.Width != src_desc.Width
                                    || cdesc.Height != src_desc.Height
                                    || cdesc.Format != src_desc.Format
                            }
                        };

                        if needs_alloc {
                            let mut dst_desc = src_desc;
                            dst_desc.Usage = D3D11_USAGE_DEFAULT;
                            dst_desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
                            dst_desc.CPUAccessFlags = 0;
                            dst_desc.MiscFlags = 0;

                            let mut dst_tex: Option<ID3D11Texture2D> = None;
                            if unsafe { d3d_device.CreateTexture2D(&dst_desc, None, Some(&mut dst_tex)) }.is_ok() {
                                if let Some(tex) = dst_tex {
                                    let mut srv: Option<ID3D11ShaderResourceView> = None;
                                    if unsafe {
                                        d3d_device.CreateShaderResourceView(&tex, None, Some(&mut srv))
                                    }
                                    .is_ok()
                                    {
                                        session.cached_texture = Some(tex);
                                        session.cached_srv = srv;
                                    }
                                }
                            }
                        }

                        if let Some(ref dst_tex) = session.cached_texture {
                            unsafe {
                                d3d_context.CopyResource(dst_tex, &src_tex);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn get_srv(&self, window_id: u64) -> Option<&ID3D11ShaderResourceView> {
        self.sessions.get(&window_id)?.cached_srv.as_ref()
    }
}
