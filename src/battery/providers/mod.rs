// Padloom battery support, ported from Joule (https://github.com/DillanCidral/Joule),
// Core/ProviderRegistry.cs and Providers/. Licensed under AGPL-3.0; see LICENSE and NOTICE.md.

//! One provider for each family of hardware. To add a device, write a provider and list it in
//! [`all`]; nothing else needs to know it exists.

use super::{Provider, Standalone};

pub mod atk_mouse;
pub mod attack_shark;
pub mod aula_f75;
pub mod beiying;
pub mod blackshark;
pub mod bluetooth;
pub mod chinese_brands;
pub mod compx;
pub mod corsair;
pub mod dualsense;
pub mod gamesir;
pub mod hyperx;
pub mod incott;
pub mod logitech;
pub mod mercury;
pub mod rapoo;
pub mod razer;
pub mod rog_pelta;
pub mod steelseries;
pub mod switch_pro;
pub mod xinput;

/// Every provider, in the order they get to claim a device (the order Joule lists them in).
pub fn all() -> (Vec<Box<dyn Provider>>, Vec<Box<dyn Standalone>>) {
    (
        vec![attack_shark::provider(), rapoo::provider(), blackshark::provider(), incott::provider(), dualsense::dualsense(), dualsense::dualshock4(), rog_pelta::provider(), switch_pro::provider(), gamesir::provider()],
        vec![
            xinput::provider(),
            bluetooth::provider(),
            logitech::provider(),
            razer::provider(),
            steelseries::provider(),
            hyperx::provider(),
            corsair::provider(),
            aula_f75::provider(),
            compx::provider(),
            atk_mouse::provider(),
            mercury::provider(),
            beiying::provider(),
            chinese_brands::provider(),
        ],
    )
}
