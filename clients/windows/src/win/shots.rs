//! Pictures of the app's own windows, for review before a release: with
//! WINDOLIVE_APP_SHOTS=<folder>, `win::app` shows Settings, the control bar,
//! the welcome tour and the command log one after another, and each is
//! taken from the screen as a person would see it, into a PNG there. Only
//! the app's windows are taken, never the whole screen.

use windows::Win32::Foundation::{HGLOBAL, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, IWICBitmapFrameEncode,
    IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, IPropertyBag2};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetWindowRect, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
};
use windows::core::GUID;

/// Runs this thread's messages for `ms`, so windows paint and animate.
pub fn pump(ms: u64) {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    let mut msg = MSG::default();
    while std::time::Instant::now() < end {
        // SAFETY: this thread's own queue.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// `hwnd`'s rectangle on screen, grown by `margin` on each side.
pub fn rect_of(hwnd: HWND, margin: i32) -> RECT {
    let mut r = RECT::default();
    // SAFETY: reads a window's rectangle.
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    RECT {
        left: r.left - margin,
        top: r.top - margin,
        right: r.right + margin,
        bottom: r.bottom + margin,
    }
}

/// The screen inside `r`, as a PNG at `path`.
pub fn grab(r: RECT, path: &std::path::Path) -> Result<(), String> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return Err(format!("shots: empty rectangle for {}", path.display()));
    }
    // SAFETY: a memory DC and DIB of our own, the screen DC released; the
    // pixels are read while the DIB lives.
    let rows = unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let out = match bmp {
            Ok(bmp) if !bits.is_null() => {
                let old = SelectObject(dc, bmp.into());
                // CAPTUREBLT: layered windows (the bar, the ring) too.
                let ok = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY | CAPTUREBLT).is_ok();
                let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
                let mut rows = Vec::with_capacity((w * h * 3) as usize);
                for p in px {
                    rows.extend_from_slice(&[(p & 0xff) as u8, (p >> 8 & 0xff) as u8, (p >> 16 & 0xff) as u8]);
                }
                SelectObject(dc, old);
                let _ = DeleteObject(bmp.into());
                ok.then_some(rows)
            }
            _ => None,
        };
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    };
    let rows = rows.ok_or("shots: the screen could not be read")?;
    let png = encode_png(w as u32, h as u32, &rows)?;
    std::fs::write(path, png).map_err(|e| format!("shots: {}: {e}", path.display()))
}

/// 24-bit BGR rows (no padding) as a PNG, with the Windows Imaging Component.
fn encode_png(w: u32, h: u32, rows: &[u8]) -> Result<Vec<u8>, String> {
    let err = |what: &'static str| move |e: windows::core::Error| format!("png: {what}: {e}");
    // SAFETY: COM is initialized on this thread; every pointer is valid for
    // its call, and COM objects are released when they drop.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(err("factory"))?;
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true).map_err(err("stream"))?;
        let encoder = factory
            .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
            .map_err(err("encoder"))?;
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .map_err(err("init"))?;
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        let mut props: Option<IPropertyBag2> = None;
        encoder.CreateNewFrame(&mut frame, &mut props).map_err(err("frame"))?;
        let frame = frame.ok_or("png: no frame")?;
        frame.Initialize(props.as_ref()).map_err(err("frame init"))?;
        frame.SetSize(w, h).map_err(err("size"))?;
        let mut format: GUID = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format).map_err(err("format"))?;
        if format != GUID_WICPixelFormat24bppBGR {
            return Err("png: encoder refused 24-bit BGR".into());
        }
        frame.WritePixels(h, w * 3, rows).map_err(err("pixels"))?;
        frame.Commit().map_err(err("frame commit"))?;
        encoder.Commit().map_err(err("commit"))?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).map_err(err("stat"))?;
        let len = stat.cbSize as usize;
        stream.Seek(0, STREAM_SEEK_SET, None).map_err(err("seek"))?;
        let mut out = vec![0u8; len];
        let mut read = 0u32;
        stream
            .Read(out.as_mut_ptr().cast(), len as u32, Some(&mut read))
            .ok()
            .map_err(err("read"))?;
        out.truncate(read as usize);
        Ok(out)
    }
}
