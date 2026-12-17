use crate::desktop::create_wallpaper_host;
use std::ffi::c_void;
use std::time::Instant;
use windows::core::{s, w, Interface, PCSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE_HARDWARE, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader,
    ID3D11RenderTargetView, ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BUFFER_DESC, D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_WRITE_DISCARD, D3D11_SDK_VERSION, D3D11_USAGE_DYNAMIC,
    D3D11_VIEWPORT,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIAdapter, IDXGIDevice, IDXGIFactory2, IDXGISwapChain1, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, PostQuitMessage,
    RegisterClassW, SetTimer, TranslateMessage, MSG, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    WM_DESTROY, WM_ERASEBKGND, WM_TIMER, WNDCLASSW,
};

#[repr(C)]
#[derive(Clone, Copy)]
struct ShaderParams {
    time: f32,
    mx: f32,
    my: f32,
    audio: f32,
    width: f32,
    height: f32,
    _pad0: f32,
    _pad1: f32,
}

const VS_SRC: &str = r#"
struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};
VSOut main(uint id : SV_VertexID) {
    VSOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}
"#;

const PS_NEBULA: &str = r#"
cbuffer Params : register(b0) {
    float time; float mx; float my; float audio;
    float width; float height; float pad0; float pad1;
};
float4 main(float4 pos : SV_POSITION, float2 uv : TEXCOORD0) : SV_TARGET {
    float aspect = width / max(height, 1.0);
    float2 p = (uv - 0.5) * float2(aspect, 1.0);
    float2 m = (float2(mx, my) - 0.5) * float2(aspect, 1.0);
    float3 col = float3(0.02, 0.03, 0.07);
    for (int i = 0; i < 4; i++) {
        float fi = (float)i;
        float2 c = float2(sin(time * (0.3 + fi * 0.11) + fi * 1.7), cos(time * (0.25 + fi * 0.09) + fi * 2.1)) * 0.32;
        c += m * (0.14 + fi * 0.03);
        float d = length(p - c);
        float glow = (0.045 + audio * 0.05) / (d * d + 0.02);
        float3 tint = (i == 0) ? float3(0.22, 0.50, 0.96) : (i == 1) ? float3(0.66, 0.33, 0.97) : (i == 2) ? float3(0.92, 0.28, 0.60) : float3(0.06, 0.72, 0.51);
        col += tint * glow * 0.35;
    }
    return float4(saturate(col), 1.0);
}
"#;

const PS_SYNTHWAVE: &str = r#"
cbuffer Params : register(b0) {
    float time; float mx; float my; float audio;
    float width; float height; float pad0; float pad1;
};
float4 main(float4 pos : SV_POSITION, float2 uv : TEXCOORD0) : SV_TARGET {
    float aspect = width / max(height, 1.0);
    float hy = 0.52 + (my - 0.5) * 0.06;
    float3 col = lerp(float3(0.04, 0.02, 0.10), float3(0.18, 0.04, 0.24), saturate(uv.y / hy));
    float2 sunPos = float2(0.5 + (mx - 0.5) * 0.08, hy - 0.06);
    float2 dSun = (uv - sunPos) * float2(aspect, 1.0);
    float rSun = 0.17 + audio * 0.04;
    if (length(dSun) < rSun && uv.y < hy) {
        float stripe = step(0.18, frac((uv.y - sunPos.y) * 28.0 - time * 0.4));
        col = lerp(float3(0.98, 0.45, 0.09), float3(0.95, 0.18, 0.45), saturate((uv.y - (sunPos.y - rSun)) / (rSun * 2.0))) * (0.35 + 0.65 * stripe);
    }
    if (uv.y >= hy) {
        float z = max(uv.y - hy, 0.002);
        float gx = (uv.x - sunPos.x) / z;
        float gy = 1.0 / z + time * 2.2;
        float lineX = smoothstep(0.06, 0.0, abs(frac(gx * 0.45) - 0.5));
        float lineY = smoothstep(0.08, 0.0, abs(frac(gy * 0.35) - 0.5));
        float grid = max(lineX, lineY) * saturate(z * 4.5);
        col = float3(0.04, 0.02, 0.09) + float3(0.92, 0.28, 0.60) * grid * (0.75 + audio * 0.8);
    }
    return float4(saturate(col), 1.0);
}
"#;

const PS_AURORA: &str = r#"
cbuffer Params : register(b0) {
    float time; float mx; float my; float audio;
    float width; float height; float pad0; float pad1;
};
float4 main(float4 pos : SV_POSITION, float2 uv : TEXCOORD0) : SV_TARGET {
    float3 col = float3(0.02, 0.04, 0.08);
    for (int i = 0; i < 3; i++) {
        float fi = (float)i;
        float wave = sin(uv.x * (4.0 + fi) + time * (0.5 + fi * 0.18) + mx * 3.0) * (0.08 + audio * 0.08);
        float yCenter = 0.35 + fi * 0.13 + (my - 0.5) * 0.08 + wave;
        float band = exp(-abs(uv.y - yCenter) * (16.0 - audio * 5.0));
        float3 tint = (i == 0) ? float3(0.06, 0.78, 0.55) : (i == 1) ? float3(0.22, 0.74, 0.97) : float3(0.55, 0.36, 0.96);
        col += tint * band * (0.55 + audio * 0.6);
    }
    return float4(saturate(col), 1.0);
}
"#;

struct D3DState {
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    rtv: ID3D11RenderTargetView,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    _dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    width: f32,
    height: f32,
    start: Instant,
    meter: Option<IAudioMeterInformation>,
    smooth_audio: f32,
}

static mut D3D: Option<D3DState> = None;

fn compile_shader(src: &str, target: PCSTR) -> Option<ID3DBlob> {
    let mut blob: Option<ID3DBlob> = None;
    unsafe {
        D3DCompile(
            src.as_ptr() as *const c_void,
            src.len(),
            None,
            None,
            None,
            s!("main"),
            target,
            0,
            0,
            &mut blob,
            None,
        )
        .ok()?;
    }
    blob
}

unsafe fn init_dcomp_d3d(hwnd: HWND, shader_name: &str) -> Option<D3DState> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1280) as u32;
    let h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(720) as u32;

    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    D3D11CreateDevice(
        None,
        D3D_DRIVER_TYPE_HARDWARE,
        None,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        None,
        D3D11_SDK_VERSION,
        Some(&mut device),
        None,
        Some(&mut context),
    )
    .ok()?;

    let device = device?;
    let context = context?;
    let dxgi_device: IDXGIDevice = device.cast().ok()?;
    let adapter: IDXGIAdapter = dxgi_device.GetAdapter().ok()?;
    let factory: IDXGIFactory2 = adapter.GetParent().ok()?;

    let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: w,
        Height: h,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        Stereo: false.into(),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
        Flags: 0,
    };

    let swap_chain = factory
        .CreateSwapChainForComposition(&device, &swap_desc, None)
        .ok()?;

    let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device).ok()?;
    let target = dcomp.CreateTargetForHwnd(hwnd, true).ok()?;
    let visual = dcomp.CreateVisual().ok()?;
    visual.SetContent(&swap_chain).ok()?;
    target.SetRoot(&visual).ok()?;
    dcomp.Commit().ok()?;

    let back_buf: ID3D11Texture2D = swap_chain.GetBuffer(0).ok()?;
    let mut rtv: Option<ID3D11RenderTargetView> = None;
    device.CreateRenderTargetView(&back_buf, None, Some(&mut rtv)).ok()?;
    let rtv = rtv?;

    let vs_blob = compile_shader(VS_SRC, s!("vs_5_0"))?;
    let ps_src = match shader_name {
        "Synthwave Grid" => PS_SYNTHWAVE,
        "Aurora Pulse" => PS_AURORA,
        _ => PS_NEBULA,
    };
    let ps_blob = compile_shader(ps_src, s!("ps_5_0"))?;

    let vs_bytes =
        std::slice::from_raw_parts(vs_blob.GetBufferPointer() as *const u8, vs_blob.GetBufferSize());
    let ps_bytes =
        std::slice::from_raw_parts(ps_blob.GetBufferPointer() as *const u8, ps_blob.GetBufferSize());

    let mut vs: Option<ID3D11VertexShader> = None;
    let mut ps: Option<ID3D11PixelShader> = None;
    device.CreateVertexShader(vs_bytes, None, Some(&mut vs)).ok()?;
    device.CreatePixelShader(ps_bytes, None, Some(&mut ps)).ok()?;

    let cb_desc = D3D11_BUFFER_DESC {
        ByteWidth: std::mem::size_of::<ShaderParams>() as u32,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        ..Default::default()
    };
    let mut cb: Option<ID3D11Buffer> = None;
    device.CreateBuffer(&cb_desc, None, Some(&mut cb)).ok()?;

    let meter = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        .ok()
        .and_then(|en| en.GetDefaultAudioEndpoint(eRender, eConsole).ok())
        .and_then(|dev| dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok());

    Some(D3DState {
        context,
        swap_chain,
        rtv,
        vs: vs?,
        ps: ps?,
        cb: cb?,
        _dcomp: dcomp,
        _target: target,
        _visual: visual,
        width: w as f32,
        height: h as f32,
        start: Instant::now(),
        meter,
        smooth_audio: 0.0,
    })
}

unsafe fn render_frame(st: &mut D3DState) {
    let raw_peak = st
        .meter
        .as_ref()
        .and_then(|m| m.GetPeakValue().ok())
        .unwrap_or(0.0);
    st.smooth_audio = st.smooth_audio * 0.8 + raw_peak * 0.2;

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let mx = (pt.x as f32 / st.width).clamp(0.0, 1.0);
    let my = (pt.y as f32 / st.height).clamp(0.0, 1.0);

    let params = ShaderParams {
        time: st.start.elapsed().as_secs_f32(),
        mx,
        my,
        audio: st.smooth_audio,
        width: st.width,
        height: st.height,
        _pad0: 0.0,
        _pad1: 0.0,
    };

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    if st
        .context
        .Map(&st.cb, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))
        .is_ok()
    {
        std::ptr::copy_nonoverlapping(&params, mapped.pData as *mut ShaderParams, 1);
        st.context.Unmap(&st.cb, 0);
    }

    let vp = D3D11_VIEWPORT {
        TopLeftX: 0.0,
        TopLeftY: 0.0,
        Width: st.width,
        Height: st.height,
        MinDepth: 0.0,
        MaxDepth: 1.0,
    };

    st.context.OMSetRenderTargets(Some(&[Some(st.rtv.clone())]), None);
    st.context.RSSetViewports(Some(&[vp]));
    st.context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    st.context.VSSetShader(&st.vs, None);
    st.context.PSSetShader(&st.ps, None);
    st.context.PSSetConstantBuffers(0, Some(&[Some(st.cb.clone())]));
    st.context.Draw(3, 0);
    let _ = st.swap_chain.Present(1, DXGI_PRESENT(0));
}

unsafe extern "system" fn shader_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER if wparam.0 == 1 => {
            if let Some(ref mut st) = D3D {
                render_frame(st);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run_shader(shader_name: String) {
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("LiveWallDCompShaderHost");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(shader_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let Some(host_hwnd) = create_wallpaper_host(class_name) else {
            return;
        };
        D3D = init_dcomp_d3d(host_hwnd, &shader_name);
        SetTimer(host_hwnd, 1, 33, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        D3D = None;
    }
}
