//! Pictures of a screen, taken on the graphics card, and written to an MP4 file by Windows'
//! own video encoder. Frames stay on the card from the screen to the encoder.

use std::path::Path;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{HSTRING, Interface, Result};

/// 100-nanosecond steps, the unit Windows times video in.
pub const SECOND: i64 = 10_000_000;

/// Starts Windows' video machinery for this program; safe to call more than once.
pub fn start_media() -> Result<()> {
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }
}

/// A screen being pictured, and the graphics card it is on.
pub struct Screen {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    manager: IMFDXGIDeviceManager,
    dup: IDXGIOutputDuplication,
    pub w: u32,
    pub h: u32,
    latest: Option<ID3D11Texture2D>,
    /// For a screen turned on its side or upside down: what turns its pictures upright.
    turn: Option<Turner>,
}

/// Windows pictures a turned screen as the card draws it, unturned. This turns each picture
/// the way the screen is, on the card.
struct Turner {
    device: ID3D11VideoDevice,
    ctx: ID3D11VideoContext,
    list: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

impl Turner {
    /// `raw` is the size the screen is pictured at, `upright` the size it is looked at.
    unsafe fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext, raw: (u32, u32), upright: (u32, u32), by: D3D11_VIDEO_PROCESSOR_ROTATION) -> Result<Self> {
        unsafe {
            let (device, ctx): (ID3D11VideoDevice, ID3D11VideoContext) = (device.cast()?, ctx.cast()?);
            let rate = DXGI_RATIONAL { Numerator: 60, Denominator: 1 };
            let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC { InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, InputFrameRate: rate, InputWidth: raw.0, InputHeight: raw.1, OutputFrameRate: rate, OutputWidth: upright.0, OutputHeight: upright.1, Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL };
            let list = device.CreateVideoProcessorEnumerator(&desc)?;
            let processor = device.CreateVideoProcessor(&list, 0)?;
            ctx.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            ctx.VideoProcessorSetStreamRotation(&processor, 0, true, by);
            Ok(Self { device, ctx, list, processor })
        }
    }

    unsafe fn turn(&self, from: &ID3D11Texture2D, to: &ID3D11Texture2D) -> Result<()> {
        unsafe {
            let mut input = None;
            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { FourCC: 0, ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } } };
            self.device.CreateVideoProcessorInputView(from, &self.list, &in_desc, Some(&mut input))?;
            let mut output = None;
            let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } } };
            self.device.CreateVideoProcessorOutputView(to, &self.list, &out_desc, Some(&mut output))?;
            let output = output.ok_or_else(windows::core::Error::empty)?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: std::mem::ManuallyDrop::new(input), ..Default::default() };
            let done = self.ctx.VideoProcessorBlt(&self.processor, &output, 0, std::slice::from_ref(&stream));
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            done
        }
    }
}

impl Screen {
    /// Opens the screen with this handle (as GDI gives it).
    pub fn open(monitor: isize) -> Result<Self> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            let mut a = 0;
            while let Ok(adapter) = factory.EnumAdapters1(a) {
                a += 1;
                let mut o = 0;
                while let Ok(output) = adapter.EnumOutputs(o) {
                    o += 1;
                    let desc = output.GetDesc()?;
                    // Dev aid: PADLOOM_CLIP_TURNED records the first screen that is turned, whichever was asked for.
                    let wanted = if std::env::var("PADLOOM_CLIP_TURNED").is_ok() { desc.Rotation != DXGI_MODE_ROTATION_IDENTITY && desc.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED } else { desc.Monitor == HMONITOR(monitor as _) };
                    if !wanted {
                        continue;
                    }
                    let (mut device, mut ctx) = (None, None);
                    D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx))?;
                    let (device, ctx): (ID3D11Device, ID3D11DeviceContext) = (device.ok_or_else(windows::core::Error::empty)?, ctx.ok_or_else(windows::core::Error::empty)?);
                    // The encoder uses the card from its own threads.
                    let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
                    let (mut token, mut manager) = (0u32, None);
                    MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                    let manager = manager.ok_or_else(windows::core::Error::empty)?;
                    manager.ResetDevice(&device, token)?;
                    let dup = output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)?;
                    let d = dup.GetDesc();
                    // A screen turned on its side is pictured as the card draws it, unturned: the
                    // pictures are that way round, and so is the video.
                    // The size in the screen's description is the one it is looked at; a screen on its
                    // side is pictured with width and height the other way round.
                    let upright = (d.ModeDesc.Width, d.ModeDesc.Height);
                    let (raw, by) = match d.Rotation {
                        DXGI_MODE_ROTATION_ROTATE90 => ((upright.1, upright.0), Some(D3D11_VIDEO_PROCESSOR_ROTATION_90)),
                        DXGI_MODE_ROTATION_ROTATE180 => (upright, Some(D3D11_VIDEO_PROCESSOR_ROTATION_180)),
                        DXGI_MODE_ROTATION_ROTATE270 => ((upright.1, upright.0), Some(D3D11_VIDEO_PROCESSOR_ROTATION_270)),
                        _ => (upright, None),
                    };
                    // If the card can't turn pictures, they are recorded as they come, unturned.
                    let turn = by.and_then(|by| Turner::new(&device, &ctx, raw, upright, by).ok());
                    let (w, h) = if turn.is_some() || by.is_none() { upright } else { raw };
                    return Ok(Self { device, ctx, manager, dup, w, h, latest: None, turn });
                }
            }
            Err(windows::core::Error::empty())
        }
    }

    /// Waits up to `wait_ms` for the screen to change and keeps the new picture. Ok(false) when
    /// nothing changed; an error when the screen went away (a new mode, a full-screen switch)
    /// and has to be opened again.
    pub fn look(&mut self, wait_ms: u32) -> Result<bool> {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            match self.dup.AcquireNextFrame(wait_ms, &mut info, &mut resource) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                Err(e) => return Err(e),
            }
            let got = (|| -> Result<bool> {
                // Only the pointer moved: the picture is as it was.
                if info.LastPresentTime == 0 {
                    return Ok(false);
                }
                let frame: ID3D11Texture2D = resource.ok_or_else(windows::core::Error::empty)?.cast()?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                frame.GetDesc(&mut desc);
                // A copy of its own, so the encoder can keep it while the screen moves on.
                let keep_desc = D3D11_TEXTURE2D_DESC { Width: desc.Width, Height: desc.Height, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32, CPUAccessFlags: 0, MiscFlags: 0 };
                let mut keep = None;
                self.device.CreateTexture2D(&keep_desc, None, Some(&mut keep))?;
                let keep = keep.ok_or_else(windows::core::Error::empty)?;
                self.ctx.CopyResource(&keep, &frame);
                let keep = match &self.turn {
                    Some(turner) => {
                        let mut upright = None;
                        self.device.CreateTexture2D(&D3D11_TEXTURE2D_DESC { Width: self.w, Height: self.h, ..keep_desc }, None, Some(&mut upright))?;
                        let upright = upright.ok_or_else(windows::core::Error::empty)?;
                        turner.turn(&keep, &upright)?;
                        upright
                    }
                    None => keep,
                };
                self.latest = Some(keep);
                Ok(true)
            })();
            let _ = self.dup.ReleaseFrame();
            got
        }
    }

    /// The card's own handle, for making a file to write to.
    pub fn card(&self) -> Card {
        Card(self.manager.clone())
    }

    pub fn has_picture(&self) -> bool {
        self.latest.is_some()
    }
}

/// The graphics card a screen is on, as the video writer wants it.
pub struct Card(IMFDXGIDeviceManager);

// Windows keeps this safe to use from any thread.
unsafe impl Send for Card {}

/// How a video is to be made.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shape {
    /// The size of the pictures going in, and of the video coming out.
    pub from: (u32, u32),
    pub to: (u32, u32),
    pub fps: u32,
    pub bits_per_second: u32,
}

/// The video size for a screen, no taller than `max_h` (0 = as the screen is), with even sides.
pub fn fit(w: u32, h: u32, max_h: u32) -> (u32, u32) {
    let (w, h) = if max_h > 0 && h > max_h { ((w as u64 * max_h as u64 / h as u64) as u32, max_h) } else { (w, h) };
    ((w & !1).max(2), (h & !1).max(2))
}

fn pack(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

/// One MP4 file of the screen's pictures being written. The sound is kept apart (see `tape`).
pub struct Writer {
    writer: IMFSinkWriter,
    video: u32,
}

// Windows' video objects may be used from any thread; they are only ever used from one at a time.
unsafe impl Send for Writer {}

impl Writer {
    pub fn create(path: &Path, card: &Card, shape: Shape) -> Result<Self> {
        unsafe {
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 4)?;
            let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
            attrs.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &card.0)?;
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            // Frames come at the screen's pace, not as fast as the encoder can take them.
            attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            attrs.SetUINT32(&MF_LOW_LATENCY, 1)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attrs)?;

            let out = MFCreateMediaType()?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, shape.bits_per_second)?;
            out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, pack(shape.to.0, shape.to.1))?;
            out.SetUINT64(&MF_MT_FRAME_RATE, pack(shape.fps, 1))?;
            out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
            let video = writer.AddStream(&out)?;

            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_ARGB32)?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, pack(shape.from.0, shape.from.1))?;
            input.SetUINT64(&MF_MT_FRAME_RATE, pack(shape.fps, 1))?;
            input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
            // A picture it can start from once a second, so a clip can be cut close to where asked.
            let mut tune = None;
            MFCreateAttributes(&mut tune, 1)?;
            let tune = tune.ok_or_else(windows::core::Error::empty)?;
            tune.SetUINT32(&CODECAPI_AVEncMPVGOPSize, shape.fps)?;
            writer.SetInputMediaType(video, &input, &tune)?;
            writer.BeginWriting()?;
            Ok(Self { writer, video })
        }
    }

    /// Writes the screen's latest picture as the frame at `at`, lasting `for_`.
    pub fn picture(&mut self, screen: &Screen, at: i64, for_: i64) -> Result<()> {
        let Some(tex) = &screen.latest else { return Ok(()) };
        unsafe {
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, tex, 0, false)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(for_)?;
            self.writer.WriteSample(self.video, &sample)
        }
    }

    /// Closes the file, making it playable. Can take a moment.
    pub fn finish(self) -> Result<()> {
        unsafe { self.writer.Finalize() }
    }
}
