//! The light that shines through the window. It keeps its colours, while its brightness is moved to
//! where the theme needs it. So names stay readable above dark and bright windows alike.

use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl};
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::UI::Composition::{CompositionBrush, CompositionEffectSourceParameter, CompositionPath, Compositor};
use windows::Win32::Foundation::{E_BOUNDS, E_NOTIMPL};
use windows::Win32::Graphics::Direct2D::{CLSID_D2D1ColorMatrix, ID2D1Factory, ID2D1Geometry};
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Ref, Result, h, implement};

/// What the glass makes of the light behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Brightness over black.
    pub floor: f32,
    /// How much of the differences in brightness stays.
    pub contrast: f32,
    /// How much of the colours stays.
    pub color: f32,
}

impl Light {
    /// Rows for red, green, blue, opacity and a constant, as Direct2D wants them.
    pub fn matrix(&self) -> [f32; 20] {
        const BRIGHTNESS: [f32; 3] = [0.299, 0.587, 0.114];
        let mut matrix = [0.0; 20];
        for (from, part) in BRIGHTNESS.iter().enumerate() {
            for to in 0..3 {
                let own = if from == to { self.color } else { 0.0 };
                matrix[from * 4 + to] = own + (self.contrast - self.color) * part;
            }
        }
        matrix[15] = 1.0;
        matrix[16..19].fill(self.floor);
        matrix
    }

    /// A brush that shows another brush in this light.
    pub fn over(&self, compositor: &Compositor, behind: &CompositionBrush) -> Result<CompositionBrush> {
        let effect: IGraphicsEffect = ColorMatrix(self.matrix()).into();
        let brush = compositor.CreateEffectFactory(&effect)?.CreateBrush()?;
        brush.SetSourceParameter(BEHIND, behind)?;
        brush.cast()
    }
}

/// The name under which the effect knows the brush it works on.
const BEHIND: &HSTRING = h!("behind");

/// The colour matrix of Direct2D in the form Windows composition takes.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct ColorMatrix([f32; 20]);

impl IGraphicsEffectSource_Impl for ColorMatrix_Impl {}

impl IGraphicsEffect_Impl for ColorMatrix_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }

    fn SetName(&self, _name: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for ColorMatrix_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1ColorMatrix)
    }

    fn GetNamedPropertyMapping(&self, _: &PCWSTR, _: *mut u32, _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingleArray(&self.0)?.cast(),
            // Colours are multiplied with the opacity already.
            1 => PropertyValue::CreateUInt32(1)?.cast(),
            2 => PropertyValue::CreateBoolean(true)?.cast(),
            _ => Err(E_BOUNDS.into()),
        }
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index == 0 { CompositionEffectSourceParameter::Create(BEHIND)?.cast() } else { Err(E_BOUNDS.into()) }
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

/// A Direct2D shape in the form Windows composition takes.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
pub(crate) struct GlassShape(ID2D1Geometry);

impl GlassShape {
    pub(crate) fn path(shape: &ID2D1Geometry) -> Result<CompositionPath> {
        let source: IGeometrySource2D = GlassShape(shape.clone()).into();
        CompositionPath::Create(&source)
    }
}

impl IGeometrySource2D_Impl for GlassShape_Impl {}

impl IGeometrySource2DInterop_Impl for GlassShape_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }

    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(light: Light, color: [f32; 3]) -> [f32; 3] {
        let matrix = light.matrix();
        [0, 1, 2].map(|to| (0..3).map(|from| color[from] * matrix[from * 4 + to]).sum::<f32>() + matrix[16 + to])
    }

    #[test]
    fn dark_and_bright_windows_give_similar_glass() {
        let light = Light { floor: 0.7, contrast: 0.25, color: 1.0 };
        let (black, white) = (seen(light, [0.0; 3]), seen(light, [1.0; 3]));
        assert!(black.iter().all(|part| (part - 0.7).abs() < 0.001));
        assert!(white.iter().all(|part| (part - 0.95).abs() < 0.001));
        let green = seen(light, [0.2, 0.5, 0.2]);
        assert!((green[1] - green[0] - 0.3).abs() < 0.001);
    }
}
