//! Texto de la isla con DirectWrite (tipografía y forma de la letra) pintado con Direct2D sobre
//! el mismo búfer de la píldora, en BGRA premultiplicado.

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC;
use windows_numerics::Vector2;

fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct Texto {
    dw: IDWriteFactory,
    formato: IDWriteTextFormat,
    destino: ID2D1DCRenderTarget,
    pincel: ID2D1SolidColorBrush,
    izquierda: f32,
    arriba: f32,
    max_ancho: f32,
    max_alto: f32,
}

impl Texto {
    /// Crea las fábricas y el destino de dibujo sobre el DC de la píldora.
    pub fn nuevo(hdc: *mut c_void, ancho_px: i32, alto_px: i32, escala: f32) -> Option<Texto> {
        unsafe {
            let dw = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED).ok()?;

            let familia = ancho("Segoe UI");
            let locale = ancho("es-ES");
            let formato = dw
                .CreateTextFormat(
                    PCWSTR(familia.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    13.0 * escala,
                    PCWSTR(locale.as_ptr()),
                )
                .ok()?;
            let _ = formato.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = formato.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = formato.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);

            let d2d = D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let destino = d2d.CreateDCRenderTarget(&props).ok()?;
            let area = RECT { left: 0, top: 0, right: ancho_px, bottom: alto_px };
            let _ = destino.BindDC(HDC(hdc), &area);

            let color = D2D1_COLOR_F { r: 0.93, g: 0.92, b: 0.90, a: 1.0 };
            let pincel = destino.CreateSolidColorBrush(&color, None).ok()?;

            Some(Texto {
                dw,
                formato,
                destino,
                pincel,
                izquierda: 36.0 * escala,
                arriba: 0.0,
                max_ancho: ancho_px as f32 - 46.0 * escala,
                max_alto: alto_px as f32,
            })
        }
    }

    /// Pinta el texto encima de lo que ya hay en el búfer.
    pub fn dibujar(&self, texto: &str) -> bool {
        unsafe {
            let mut w = ancho(texto);
            if w.last() == Some(&0) {
                w.pop(); // CreateTextLayout no quiere el cero final
            }
            let layout = match self.dw.CreateTextLayout(&w, &self.formato, self.max_ancho, self.max_alto)
            {
                Ok(l) => l,
                Err(_) => return false,
            };
            self.destino.BeginDraw();
            self.destino.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.destino.DrawTextLayout(
                Vector2 { x: self.izquierda, y: self.arriba },
                &layout,
                &self.pincel,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
            self.destino.EndDraw(None, None).is_ok()
        }
    }
}
