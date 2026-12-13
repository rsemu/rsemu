//! The display adapters under their old `host::display` names.
//!
//! Each adapter lives with its device family now (`dev::ppu::display`,
//! `dev::gb::display`, …) and registers a
//! [`DisplayHook`](super::DisplayHook) in the catalog; a frontend iterates the
//! hooks. This module is what keeps today's spellings working on top of that,
//! and it is the umbrella's (`docs/split/design.md` §2.3, §8.3): naming every
//! family at once is what a composition does, and what a seam must not.

#[cfg(feature = "dev-amiga")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-amiga")))]
pub use rsemu_dev_amiga::amiga::display as amiga;

#[cfg(feature = "dev-bcm2835")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-bcm2835")))]
pub use rsemu_dev_bcm2835::display as bcm2835;

#[cfg(feature = "dev-gb")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-gb")))]
pub use rsemu_dev_gb::display as gb;

#[cfg(feature = "dev-lcdc")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-lcdc")))]
pub use rsemu_dev_display::lcd::display as lcd;

#[cfg(feature = "dev-mac")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-mac")))]
pub use rsemu_dev_mac::display as mac;

#[cfg(feature = "dev-nes")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-nes")))]
pub use rsemu_dev_nes::ppu::display as nes;

#[cfg(feature = "dev-nes")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-nes")))]
pub use rsemu_dev_nes::ppu::palette;

#[cfg(feature = "dev-pc")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-pc")))]
pub use rsemu_dev_pc::display as pc;

#[cfg(feature = "dev-rcar")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-rcar")))]
pub use rsemu_dev_rcar::rcar::display as rcar;

#[cfg(feature = "dev-sms")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-sms")))]
pub use rsemu_dev_sms::display as sms;

#[cfg(feature = "dev-snes")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-snes")))]
pub use rsemu_dev_snes::display as snes;

/// The device-owned framebuffer adapter, at its old path: the panel scanout
/// from the display family, and an interception over **every** panel class
/// this build has, whichever family carries it.
#[cfg(any(
    feature = "dev-ssd1306",
    feature = "dev-ssd16xx",
    feature = "dev-ssd1322",
    feature = "dev-st77xx",
    feature = "dev-uc81xx",
    feature = "dev-ili9488",
    feature = "dev-sharp-memlcd",
    feature = "dev-stm32-ltdc",
    feature = "dev-dsi-panel"
))]
#[cfg_attr(
    docsrs,
    doc(cfg(any(
        feature = "dev-ssd1306",
        feature = "dev-ssd16xx",
        feature = "dev-ssd1322",
        feature = "dev-st77xx",
        feature = "dev-uc81xx",
        feature = "dev-ili9488",
        feature = "dev-sharp-memlcd",
        feature = "dev-stm32-ltdc",
        feature = "dev-dsi-panel"
    )))
)]
pub mod panel {
    pub use rsemu_dev_display::lcd::panel_display::PanelScanout;

    /// The interception that gets a host an `Arc<dyn Panel>` out of a
    /// described machine, over every panel class in the build.
    pub mod capture {
        use rsemu_core::error::Result;
        use rsemu_core::machine::BuildOptions;
        use rsemu_dev_display::lcd::panel::PanelClass;

        pub use rsemu_dev_display::lcd::panel_display::capture::{
            CAPTURE_NAME, install_classes, take,
        };

        /// Replace every compiled-in panel class's constructor in `options`
        /// with one that keeps a handle, leaving every other class alone.
        ///
        /// # Errors
        ///
        /// [`rsemu_core::Error::Config`] if something else has already claimed
        /// this build's capture table under [`CAPTURE_NAME`].
        pub fn install(options: &mut BuildOptions) -> Result<()> {
            install_classes(options, &classes())
        }

        /// Every device class in this build that owns a framebuffer: the
        /// display family's, then the other families'.
        #[must_use]
        pub fn classes() -> alloc::vec::Vec<PanelClass> {
            #[allow(unused_mut)]
            let mut out = rsemu_dev_display::lcd::panel_display::capture::classes();
            #[cfg(all(
                feature = "dev-rp2350",
                any(
                    feature = "dev-ssd1306",
                    feature = "dev-ssd16xx",
                    feature = "dev-st77xx",
                    feature = "dev-uc81xx"
                )
            ))]
            out.push(rsemu_dev_rp2::dvi::DVI_PANEL);
            #[cfg(feature = "dev-stm32-ltdc")]
            out.push(rsemu_dev_stm32::ltdc::LTDC_PANEL);
            out
        }
    }
}
