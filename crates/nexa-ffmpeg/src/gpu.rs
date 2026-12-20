//! Graphics adapters, to try only the hardware encoders they can run.

use crate::encode::Encoder;

pub const AMD: u32 = 0x1002;
pub const NVIDIA: u32 = 0x10DE;
pub const INTEL: u32 = 0x8086;

/// The vendor whose adapter runs a hardware encoder.
fn vendor_of(encoder: Encoder) -> Option<u32> {
    match encoder {
        Encoder::HevcAmf => Some(AMD),
        Encoder::HevcNvenc => Some(NVIDIA),
        Encoder::HevcQsv => Some(INTEL),
        Encoder::SvtAv1 | Encoder::X265 => None,
    }
}

/// The encoders worth a trial: software ones, and hardware ones of a present
/// vendor in the order of `vendors`. Without any detected vendor all stay, and
/// the trial alone decides.
pub fn select(encoders: &[Encoder], vendors: &[u32]) -> Vec<Encoder> {
    if vendors.is_empty() {
        return encoders.to_vec();
    }

    let software = |wanted: Encoder| encoders.iter().copied().filter(move |&it| it == wanted);
    let hardware = vendors.iter().flat_map(|&vendor| {
        encoders
            .iter()
            .copied()
            .filter(move |&encoder| vendor_of(encoder) == Some(vendor))
    });

    software(Encoder::SvtAv1)
        .chain(hardware)
        .chain(software(Encoder::X265))
        .collect()
}

/// PCI vendor ids of the hardware adapters, the one with the most video memory
/// first, so a discrete card precedes integrated graphics. Empty when DXGI
/// cannot tell.
#[cfg(windows)]
pub fn vendors() -> Vec<u32> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };

    // SAFETY: DXGI calls on interfaces owned by this function.
    let adapters = unsafe {
        CreateDXGIFactory1::<IDXGIFactory1>().map(|factory| {
            (0..)
                .map_while(|index| factory.EnumAdapters1(index).ok())
                .filter_map(|adapter| adapter.GetDesc1().ok())
                .filter(|info| info.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
                .map(|info| (info.DedicatedVideoMemory, info.VendorId))
                .collect::<Vec<_>>()
        })
    };
    let vendors = match adapters {
        Ok(adapters) => by_memory(adapters),
        Err(error) => {
            tracing::warn!(operation = "gpu_detect", reason = %error, "DXGI is unavailable");
            Vec::new()
        }
    };
    tracing::info!(
        operation = "gpu_detect",
        ?vendors,
        "Graphics adapters detected"
    );

    vendors
}

#[cfg(not(windows))]
pub fn vendors() -> Vec<u32> {
    Vec::new()
}

#[cfg(windows)]
fn by_memory(mut adapters: Vec<(usize, u32)>) -> Vec<u32> {
    adapters.sort_by_key(|&(memory, _)| std::cmp::Reverse(memory));
    let mut vendors = Vec::new();
    for (_, vendor) in adapters {
        if !vendors.contains(&vendor) {
            vendors.push(vendor);
        }
    }

    vendors
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Encoder; 5] = Encoder::ALL;

    #[test]
    fn hardware_encoders_follow_the_present_adapters() {
        assert_eq!(
            select(&ALL, &[AMD]),
            [Encoder::SvtAv1, Encoder::HevcAmf, Encoder::X265]
        );
        assert_eq!(
            select(&ALL, &[NVIDIA, INTEL]),
            [
                Encoder::SvtAv1,
                Encoder::HevcNvenc,
                Encoder::HevcQsv,
                Encoder::X265
            ]
        );
    }

    #[test]
    fn unknown_adapters_leave_every_encoder_to_the_trial() {
        assert_eq!(select(&ALL, &[]), ALL);
    }

    #[cfg(windows)]
    #[test]
    fn the_adapter_with_more_memory_comes_first() {
        let adapters = vec![(128, INTEL), (8192, AMD), (64, AMD)];

        assert_eq!(by_memory(adapters), [AMD, INTEL]);
    }
}
