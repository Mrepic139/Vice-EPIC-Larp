//! Photo mode's colour filters (the GG API's `photo_filter`): Warm, Cool,
//! Noir (black and white), Vivid and Film, drawn over the whole picture at
//! the present, after the title's planes and before the layer's panels, so
//! a photo ([`crate::photo`]) has the filter and none of the panels.
//!
//! Only while the layer's panels are hidden for photo mode
//! ([`crate::overlay::hidden`]): a filter left set by a mod that is gone
//! draws nothing once photo mode is off. A present with a filter is a plain
//! one ([`wanted`]): frame generation steps aside while it is on (the world
//! of photo mode stands still; there is nothing to generate between its
//! frames), and the filter is never put on a generated frame.
//!
//! A shader of the layer's own, compiled at run time like the planes'
//! (`crate::planes`); the title's shaders and their translation are not
//! touched. The picture is copied into a texture of ours first (a pass
//! cannot read the buffer it draws into), then drawn back through the
//! filter. The colours are worked on as linear light relative to white:
//! SDR's display values decoded with a 2.2 gamma, HDR10's PQ as nits over
//! the paper white (in BT.2020), scRGB as it is (1.0 is 80 nits).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// The filters by number, 0 for none (the GG API's `photo_filter` values).
pub const FILTERS: [&str; 6] = ["Off", "Warm", "Cool", "Noir", "Vivid", "Film"];

const SOURCE: &str = r#"
Texture2D<float4> frame : register(t0);
cbuffer Params : register(b0) {
    uint filter;
    uint encoding;
    float white_nits;
};
struct Corner {
    float4 at : SV_Position;
};
Corner corner(uint i : SV_VertexID) {
    Corner c;
    float2 uv = float2(float(i & 1), float(i >> 1)) * 2.0;
    c.at = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    return c;
}
float3 pq_to_nits(float3 pq) {
    float3 p = pow(max(pq, 0.0), 1.0 / 78.84375);
    float3 num = max(p - 0.8359375, 0.0);
    float3 den = max(18.8515625 - 18.6875 * p, 1e-6);
    return pow(num / den, 1.0 / 0.1593017578125) * 10000.0;
}
float3 nits_to_pq(float3 nits) {
    float3 y = saturate(nits / 10000.0);
    float3 p = pow(y, 0.1593017578125);
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
}
// A contrast curve on the part up to white, in gamma space: `k` of an S
// (smoothstep) mixed in, blacks lifted to `lift`; white stays white and
// what is above it (HDR) is left as it is.
float3 curve(float3 v, float k, float lift) {
    float3 g = pow(saturate(v), 1.0 / 2.2);
    float3 s = g * g * (3.0 - 2.0 * g);
    float3 c = pow(lerp(g, s, k) * (1.0 - lift) + lift, 2.2);
    return (v <= 1.0) ? c : v;
}
float3 saturation(float3 c, float s, float y) {
    return max(y + (c - y) * s, 0.0);
}
float4 texel(Corner c) : SV_Target {
    float4 px = frame.Load(int3(int2(c.at.xy), 0));
    float3 lin;
    if (encoding == 1u) {
        lin = pq_to_nits(px.rgb) / white_nits;
    } else if (encoding == 2u) {
        lin = px.rgb * (80.0 / white_nits);
    } else {
        lin = pow(saturate(px.rgb), 2.2);
    }
    float3 weights = (encoding == 1u) ? float3(0.2627, 0.6780, 0.0593) : float3(0.2126, 0.7152, 0.0722);
    float y = dot(lin, weights);
    if (filter == 1u) {
        lin = lin * float3(1.08, 1.0, 0.86);
    } else if (filter == 2u) {
        lin = lin * float3(0.90, 0.98, 1.10);
    } else if (filter == 3u) {
        lin = curve(float3(y, y, y), 0.6, 0.0);
    } else if (filter == 4u) {
        lin = curve(saturation(lin, 1.35, y), 0.25, 0.0);
    } else if (filter == 5u) {
        lin = curve(saturation(lin, 0.82, y) * float3(1.03, 1.0, 0.94), 0.35, 0.03);
    }
    float3 shown;
    if (encoding == 1u) {
        shown = nits_to_pq(lin * white_nits);
    } else if (encoding == 2u) {
        shown = lin * (white_nits / 80.0);
    } else {
        shown = pow(saturate(lin), 1.0 / 2.2);
    }
    return float4(shown, px.a);
}
"#;

/// The filter asked for (an index of [`FILTERS`]).
static FILTER: AtomicU32 = AtomicU32::new(0);

/// Asks for filter `n` of [`FILTERS`] (0, or a number past them, for none).
pub fn set(n: u32) {
    FILTER.store(if (n as usize) < FILTERS.len() { n } else { 0 }, Ordering::Relaxed);
}

/// The filter asked for (0: none), whether or not it is drawn now.
pub fn current() -> u32 {
    FILTER.load(Ordering::Relaxed)
}

/// The filter drawn at this present, if any: one asked for, while photo
/// mode hides the panels.
pub(crate) fn wanted() -> Option<u32> {
    let n = current();
    (n != 0 && crate::overlay::hidden()).then_some(n)
}

/// The pass: its heap of views, root signature, and a pipeline for each
/// back buffer format (`None`: the host refused).
struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    root: ID3D12RootSignature,
    made: Mutex<Vec<(i32, Option<ID3D12PipelineState>)>>,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

/// Views in the pass's heap, used as a ring: a view lasts until its list
/// has run, and a present makes one.
const VIEWS: u32 = 8;

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| match Pass::new(device) {
        Ok(pass) => Some(pass),
        Err(e) => {
            tracing::warn!(error = %e, "photo filters: nothing to draw them with; photos are taken without them");
            None
        }
    })
    .as_ref()
}

impl Pass {
    fn new(device: &ID3D12Device) -> windows::core::Result<Pass> {
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let range = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
        };
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &range },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 3 },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
        ];
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            NumStaticSamplers: 0,
            pStaticSamplers: std::ptr::null(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
        };
        // SAFETY: the description points at the live parameters and range;
        // the blob's bytes are used before it is dropped; plain heap
        // creation and queries.
        unsafe {
            let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
            D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)?;
            let blob = blob.ok_or_else(windows::core::Error::empty)?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            Ok(Pass {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                next: AtomicU32::new(0),
                root,
                made: Mutex::default(),
            })
        }
    }

    fn pipeline(&self, device: &ID3D12Device, format: DXGI_FORMAT) -> Option<ID3D12PipelineState> {
        let mut made = self.made.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, pipeline)) = made.iter().find(|m| m.0 == format.0) {
            return pipeline.clone();
        }
        let pipeline = match self.make(device, format) {
            Ok(pipeline) => Some(pipeline),
            Err(e) => {
                tracing::warn!(error = %e, format = format.0, "photo filters: no pipeline for this format; not drawn");
                None
            }
        };
        made.push((format.0, pipeline.clone()));
        pipeline
    }

    fn make(&self, device: &ID3D12Device, format: DXGI_FORMAT) -> windows::core::Result<ID3D12PipelineState> {
        use windows::core::s;
        let vs = crate::host::compile(SOURCE, s!("corner"), s!("vs_5_1"))?;
        let ps = crate::host::compile(SOURCE, s!("texel"), s!("ps_5_1"))?;
        let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() };
        let mut blending = D3D12_BLEND_DESC::default();
        blending.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
        let mut targets = [DXGI_FORMAT_UNKNOWN; 8];
        targets[0] = format;
        // SAFETY: the description points at live data through the call.
        unsafe {
            let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&self.root),
                VS: code(&vs[..]),
                PS: code(&ps[..]),
                BlendState: blending,
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                RTVFormats: targets,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            device.CreateGraphicsPipelineState(&desc)
        }
    }
}

/// The copy of the picture the filter reads: its size and format, the
/// texture, and whether it was last left readable by pixel shaders (else
/// a copy destination).
struct Copy {
    key: (u64, u32, i32),
    texture: ID3D12Resource,
    readable: bool,
}

// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Copy {}

static COPY: Mutex<Option<Copy>> = Mutex::new(None);

/// A texture like `back` that shaders can read, in the copy-destination state.
fn make_copy(device: &ID3D12Device, back: &D3D12_RESOURCE_DESC) -> Option<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Alignment: 0,
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: D3D12_RESOURCE_FLAG_NONE,
        MipLevels: 1,
        DepthOrArraySize: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..*back
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a texture.
    let result = unsafe {
        device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made)
    };
    match (result, made) {
        (Ok(()), Some(t)) => {
            crate::hostmem::committed(crate::hostmem::Pool::Diagnostics, &heap, &t);
            Some(t)
        }
        (result, _) => {
            tracing::warn!(
                "photo filters: no copy of the picture ({}x{}, format {}: {result:?}); not drawn",
                back.Width,
                back.Height,
                back.Format.0
            );
            None
        }
    }
}

/// Records filter `filter` over `back` (of `size` and `format`, in the
/// copy-source state) into `list`, a list of the layer's own. True if it
/// was drawn: `back` is then a render target; false leaves it as it was.
pub(crate) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    filter: u32,
) -> bool {
    let Some(pass) = pass(&host.device) else { return false };
    let Some(pipeline) = pass.pipeline(&host.device, format) else { return false };
    // SAFETY: a plain query of a live resource.
    let desc = unsafe { back.GetDesc() };
    let key = (desc.Width, desc.Height, desc.Format.0);
    let mut copy = COPY.lock().unwrap_or_else(|e| e.into_inner());
    if copy.as_ref().is_some_and(|c| c.key != key) {
        // Lists sent before may still read it.
        if let Some(old) = copy.take() {
            crate::host::retire(old);
        }
    }
    if copy.is_none() {
        let texture = make_copy(&host.device, &desc);
        *copy = texture.map(|texture| Copy { key, texture, readable: false });
    }
    let Some(c) = copy.as_mut() else { return false };
    let encoding: u32 = match format {
        DXGI_FORMAT_R10G10B10A2_UNORM if crate::hdr::hdr_active() => 1,
        DXGI_FORMAT_R16G16B16A16_FLOAT => 2,
        _ => 0,
    };
    let white = crate::hdr::paper_white().max(1.0);
    let slot = pass.next.fetch_add(1, Ordering::Relaxed) % VIEWS;
    let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: desc.Format,
        ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
        },
    };
    let cpu = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: pass.cpu + (slot * pass.step) as usize };
    let gpu = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) };
    let target = host.rtv(0, Some(back), None);
    use crate::host::transition;
    // SAFETY: an open list; live resources in the states named; a slot of
    // our heap (the ring is far longer than the lists in flight with a
    // filter, each of which the present waits for).
    unsafe {
        if c.readable {
            list.ResourceBarrier(&[transition(
                &c.texture,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            )]);
        }
        list.CopyResource(&c.texture, back);
        list.ResourceBarrier(&[
            transition(&c.texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE),
            transition(back, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET),
        ]);
        c.readable = true;
        host.device.CreateShaderResourceView(&c.texture, Some(&view), cpu);
        list.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        list.SetGraphicsRootSignature(&pass.root);
        list.SetPipelineState(&pipeline);
        list.SetGraphicsRootDescriptorTable(0, gpu);
        let constants = [filter, encoding, white.to_bits()];
        list.SetGraphicsRoot32BitConstants(1, constants.len() as u32, constants.as_ptr().cast(), 0);
        list.OMSetRenderTargets(1, Some(&target), false, None);
        list.RSSetViewports(&[D3D12_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: size[0] as f32,
            Height: size[1] as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }]);
        list.RSSetScissorRects(&[RECT { left: 0, top: 0, right: size[0] as i32, bottom: size[1] as i32 }]);
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
        list.DrawInstanced(3, 1, 0, 0);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_shader_compiles_with_fxc() {
        use windows::core::s;
        assert!(crate::host::compile(SOURCE, s!("corner"), s!("vs_5_1")).is_ok());
        assert!(crate::host::compile(SOURCE, s!("texel"), s!("ps_5_1")).is_ok());
    }

    #[test]
    fn a_filter_past_the_list_is_none() {
        set(9);
        assert_eq!(current(), 0);
        set(3);
        assert_eq!(FILTERS[current() as usize], "Noir");
        set(0);
    }
}
