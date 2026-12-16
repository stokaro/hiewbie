//! Keep analyst-supplied NES data in the shared editor session.

use crate::formats::nes::{AssetProfile, AssetView, CartridgeSnapshot};
use crate::{ByteSource, Editor, Error};

impl<S: ByteSource> Editor<S> {
    #[must_use]
    pub fn nes_profile(&self) -> Option<&AssetProfile> {
        self.executable()?.nes.as_ref()?;
        self.analysis.nes_profile.as_deref()
    }

    pub fn set_nes_profile(&mut self, profile: AssetProfile) -> Result<Vec<AssetView>, Error> {
        self.refresh_analysis();
        let cart = self
            .analysis
            .executable
            .as_ref()
            .and_then(|image| image.nes.as_ref())
            .ok_or(Error::Unavailable("No current NES cartridge"))?;
        // Never retire a valid profile on a failed load.
        let mut views = profile.resolve(&mut self.document, cart)?;
        if self.nes_profile() != Some(&profile) {
            let mut context = self.nes_bank_context();
            context.revision = context
                .revision
                .checked_add(1)
                .ok_or(Error::Unavailable("NES context exhausted"))?;
            self.change_nes_context(context);
            for view in &mut views {
                view.context = context;
            }
            self.analysis.nes_profile = Some(Box::new(profile));
        }
        Ok(views)
    }

    pub fn nes_snapshot(&mut self) -> Result<CartridgeSnapshot, Error> {
        self.refresh_analysis();
        let image = self
            .analysis
            .executable
            .as_ref()
            .ok_or(Error::Unavailable("No current NES cartridge"))?;
        CartridgeSnapshot::build(
            &mut self.document,
            image,
            self.analysis.nes_profile.as_deref(),
        )
    }
}
